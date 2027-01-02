// SPDX-License-Identifier: AGPL-3.0-only

//! Whom a message is from in an encrypted channel, and what the phone does
//! about those that it cannot read.

use futures::FutureExt;

use super::*;

pub(super) type Keys = BoxStream<'static, Vec<(RoomId, RoomKeyId)>>;

impl Phone {
    /// Looks again at the messages for whose keys there was news in `keys`.
    pub(super) async fn opens(&self, keys: &mut Keys) {
        while let Some(Some(news)) = keys.next().now_or_never() {
            for (room, key) in news {
                self.channels.open(&room, &key).await.unwrap();
            }
        }
    }

    async fn waits(&self) -> usize {
        self.channels.waiting().await.unwrap().len()
    }
}

/// `body` as the message number `seq` of its sender's phone.
pub(super) fn numbered(body: &str, seq: u64) -> Value {
    json!({ "msgtype": "m.text", "body": body, "org.usir.number": { "v": 1, "epoch": 1, "seq": seq } })
}

/// `event` as this phone opened it: from `device`, if its key came from there,
/// of the identity with `master_key`, if that is known.
pub(super) fn opened(event: RoomEvent, device: Option<&str>, master_key: Option<&str>) -> RoomEvent {
    let encryption = EventEncryption::Decrypted {
        sender_device: device.map(Into::into),
        sender_master_key: master_key.map(MasterKey::new),
        room_key: RoomKeyId::new("key"),
    };
    RoomEvent { encryption, ..event }
}

#[tokio::test]
async fn a_message_says_how_sure_it_is_whose_it_is() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let text = |id| community.text(id, "bob");
    alice
        .hear_of(&[&opened(text("sure"), Some("BOB"), Some("bob's"))])
        .await;
    alice.hear_of(&[&opened(text("unsigned"), Some("BOB"), None)]).await;
    alice.hear_of(&[&opened(text("passed on"), None, None)]).await;
    alice.hear_of(&[&text("plain")]).await;
    let shown = [
        "sure",
        "unsigned, UnknownDevice",
        "passed on, UnknownDevice",
        "plain, NotEncrypted",
    ];
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    assert_eq!(alice.stands().await, stand(&shown, 4, start));
}

#[tokio::test]
async fn what_does_not_follow_the_format_does_no_harm() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let sealed = |id, content| RoomEvent {
        encryption: EventEncryption::UnableToDecrypt,
        ..community.event(id, "bob", "m.room.encrypted", content)
    };
    let message = |id, content| opened(community.event(id, "bob", "m.room.message", content), Some("BOB"), None);
    let mark = json!({ "msgtype": "m.text", "body": "marked", "org.usir.local": { "doubt": "handed_over" } });
    alice
        .hear_of(&[
            &sealed("no key", json!({ "algorithm": "m.megolm.v1.aes-sha2" })),
            &sealed("nothing", json!(null)),
            &message("no object", json!("hello")),
            // Another app says so that there is nothing to say any more.
            &message("empty", json!({})),
            &message("marked", mark),
        ])
        .await;
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    let shown = ["Damaged", "Damaged", "Damaged", "marked, UnknownDevice"];
    assert_eq!(alice.stands().await, stand(&shown, 4, start));
}

#[tokio::test]
async fn a_message_opens_when_its_key_comes() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let mut keys = alice.matrix.room_keys();
    community.server.delay_room_keys(&community.room, &alice.me).unwrap();
    let bob = community.member("bob").await;
    bob.says("one").await;
    alice.sync().await;
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    assert_eq!(alice.stands().await, stand(&["KeyMissing"], 1, start));
    assert_eq!(alice.waits().await, 1);
    let before = alice.messages().await;

    // Other news change nothing.
    alice
        .channels
        .open(&community.room, &RoomKeyId::new("other"))
        .await
        .unwrap();
    let key = alice.channels.waiting().await.unwrap().remove(0);
    alice.channels.open(&key.0, &key.1).await.unwrap();
    assert_eq!(alice.messages().await, before);

    community.server.deliver_room_keys(&community.room, &alice.me).unwrap();
    alice.opens(&mut keys).await;
    assert_eq!(alice.stands().await, stand(&["one"], 1, start));
    assert_eq!(alice.waits().await, 0);
    let now = alice.messages().await;
    assert_eq!((&now[0].id, now[0].timestamp), (&before[0].id, before[0].timestamp));
}

/// Whoever lets the account in again hands the keys over with the invitation:
/// the phone has them before a sync says that the account is there. If much was
/// said since, the sync does not even say how it came in.
#[tokio::test]
async fn what_waits_for_its_key_opens_when_the_account_comes_back() {
    for (was_closed, said_since) in [(false, 1), (true, 1), (false, 12), (true, 12)] {
        let community = Community::new(true).await;
        let (mut alice, bob) = (community.member("alice").await, community.member("bob").await);
        bob.says("one").await;
        alice.sync().await;
        // From when she is out of the community on nobody gives her a key, and
        // a moment later she is out of the channel, too.
        alice.matrix.leave(&community.space).await.unwrap();
        bob.sync().await;
        bob.says("two").await;
        alice.matrix.leave(&community.room).await.unwrap();
        alice.sync().await;
        bob.says("three").await;
        assert_eq!(alice.stands().await.0, ["one", "KeyMissing"]);

        if was_closed {
            alice = community.reopen(alice).await;
        }
        let mut keys = alice.matrix.room_keys();
        community.server.force_join(&community.space, &alice.me).unwrap();
        bob.sync().await;
        let since = Timestamp::from_millis(0);
        let invited = bob.matrix.invite_with_history(&community.room, &alice.me, since, None);
        invited.await.unwrap();
        alice.sync().await;
        alice.matrix.join(&community.room).await.unwrap();
        alice.opens(&mut keys).await;
        bob.sync().await;
        let later: Vec<_> = (0..said_since).map(|at| format!("later {at}")).collect();
        for body in &later {
            bob.says(body).await;
        }
        alice.sync().await;
        if said_since == 1 {
            // Without anything else from the server.
            assert_eq!(alice.stands().await.0[..2], ["one", "two, HandedOver"], "{was_closed}");
        }
        alice.fills(&alice.gap_after("one").await).await;
        let mut all = vec!["one", "two, HandedOver", "three, HandedOver"];
        all.extend(later.iter().map(String::as_str));
        assert_eq!(alice.stands().await.0, all, "{was_closed}");
        assert_eq!(alice.waits().await, 0);
    }
}

#[tokio::test]
async fn it_turns_out_later_whose_a_message_is() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let mut keys = alice.matrix.room_keys();
    community.server.withhold_identity(&user("bob"), true);
    let bob = community.member("bob").await;
    bob.says("one").await;
    alice.sync().await;
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    assert_eq!(alice.stands().await, stand(&["one, UnknownDevice"], 1, start));
    alice.opens(&mut keys).await;
    assert_eq!(alice.waits().await, 1);

    community.server.withhold_identity(&user("bob"), false);
    alice.sync().await;
    alice.opens(&mut keys).await;
    assert_eq!(alice.stands().await, stand(&["one"], 1, start));
    assert_eq!(alice.waits().await, 0);
}

#[tokio::test]
async fn a_server_shows_a_message_only_once() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let (server, room) = (&community.server, &community.room);
    let one = bob.sends(numbered("one", 1)).await;
    // Bob's phone forgot what number it was at.
    bob.sends(numbered("two", 1)).await;
    alice.sync().await;
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    assert_eq!(alice.stands().await, stand(&["one", "two"], 2, start));
    server.replay_message(room, &one).unwrap();
    alice.sync().await;
    server.replay_message(room, &one).unwrap();
    server.replay_message(room, &one).unwrap();
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["one", "two"], 2, start));

    // Both in one sync.
    let three = bob.sends(numbered("three", 3)).await;
    server.replay_message(room, &three).unwrap();
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["one", "two", "three"], 3, start));

    // Without a number nobody can tell.
    let four = bob.says("four").await;
    server.replay_message(room, &four).unwrap();
    alice.sync().await;
    let shown = stand(&["one", "two", "three", "four", "four"], 5, start);
    assert_eq!(alice.stands().await, shown);
}

/// Whoever makes a notification of a message reads it by themselves.
#[tokio::test]
async fn others_can_ask_whether_a_message_is_a_copy() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let is_copy = async |event: &EventId| {
        let event = alice.matrix.event(&alice.room, event).await.unwrap();
        super::super::is_copy(&*alice.archive, &event).await.unwrap()
    };
    let one = bob.sends(numbered("one", 1)).await;
    alice.sync().await;
    let copy = community.server.replay_message(&community.room, &one).unwrap();
    // What it says of itself changes nothing.
    let mut boasts = numbered("two", 2);
    boasts["org.usir.local"] = json!({ "stamp": "another" });
    let two = bob.sends(boasts).await;
    assert!(is_copy(&copy).await);
    assert!(!is_copy(&one).await && !is_copy(&two).await);
    alice.sync().await;
    let copy = community.server.replay_message(&community.room, &two).unwrap();
    assert!(is_copy(&copy).await);
    assert!(!is_copy(&two).await);

    // Of these nobody can tell.
    let mut plain = community.text("plain", "bob");
    plain.content = numbered("two", 2);
    let without = opened(community.text("two", "bob"), Some("BOB"), Some("bob's"));
    for event in [plain, without] {
        assert!(!super::super::is_copy(&*alice.archive, &event).await.unwrap());
    }
}

#[tokio::test]
async fn a_copy_goes_when_its_key_comes() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let mut keys = alice.matrix.room_keys();
    community.server.delay_room_keys(&community.room, &alice.me).unwrap();
    let bob = community.member("bob").await;
    let one = bob.sends(numbered("one", 1)).await;
    community.server.replay_message(&community.room, &one).unwrap();
    bob.sends(numbered("two", 2)).await;
    alice.sync().await;
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    let sealed = stand(&["KeyMissing", "KeyMissing", "KeyMissing"], 3, start);
    assert_eq!(alice.stands().await, sealed);

    community.server.deliver_room_keys(&community.room, &alice.me).unwrap();
    alice.opens(&mut keys).await;
    assert_eq!(alice.stands().await, stand(&["one", "two"], 2, start));
    assert_eq!(alice.messages().await[0].event_id, Some(one));
    assert_eq!(alice.waits().await, 0);
}

/// The servers cannot know who takes an encrypted message back. What their
/// operator does the phone notes, and deletes nothing either.
#[tokio::test]
async fn a_server_alone_deletes_nothing_that_can_be_read() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let mut keys = alice.matrix.room_keys();
    community.server.delay_room_keys(&community.room, &alice.me).unwrap();
    let bob = community.member("bob").await;
    let secret = bob.says("secret").await;
    alice.sync().await;
    community.server.deliver_room_keys(&community.room, &alice.me).unwrap();
    alice.opens(&mut keys).await;
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    assert_eq!(alice.stands().await, stand(&["secret"], 1, start));
    bob.matrix.redact(&community.room, &secret).await.unwrap();
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["secret"], 1, start));
    community.service.redact(&community.room, &secret).await.unwrap();
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["secret, deleted"], 1, start));

    // Of these there is nothing that anybody vouches for.
    let sealed = RoomEvent {
        encryption: EventEncryption::UnableToDecrypt,
        ..community.event("sealed", "bob", "m.room.encrypted", json!({ "session_id": "gone" }))
    };
    let plain = community.text("plain", "bob");
    alice.hear_of(&[&sealed, &plain]).await;
    for message in [&sealed, &plain] {
        let redacts = json!({ "redacts": message.event_id });
        let id = format!("no {}", message.event_id);
        alice
            .hear_of(&[&community.event(&id, "bob", "m.room.redaction", redacts)])
            .await;
    }
    let shown = [
        "secret, deleted",
        "recalled by Sender",
        "recalled by Sender, NotEncrypted",
    ];
    assert_eq!(alice.stands().await, stand(&shown, 1, start));
    // Its key does not bring it back.
    alice
        .channels
        .open(&community.room, &RoomKeyId::new("gone"))
        .await
        .unwrap();
    assert_eq!(alice.stands().await, stand(&shown, 1, start));
    assert_eq!(alice.waits().await, 0);
}

/// Also when the phone finds out later whose it is.
#[tokio::test]
async fn a_message_that_the_operator_deleted_goes_on_saying_so() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let mut keys = alice.matrix.room_keys();
    community.server.withhold_identity(&user("bob"), true);
    let bob = community.member("bob").await;
    let one = bob.says("one").await;
    alice.sync().await;
    // Of one that it has deleted itself the fake server has no key any more.
    let deletion = json!({ "redacts": one });
    let deletion = community.event("deletion", "usir-service", "m.room.redaction", deletion);
    let start = Some(Start::Joined(SinceJoinedReason::WithoutHistoryKeys));
    for _ in 0..2 {
        alice.hear_of(&[&deletion]).await;
        let shown = stand(&["one, UnknownDevice, deleted"], 1, start);
        assert_eq!(alice.stands().await, shown);
    }

    community.server.withhold_identity(&user("bob"), false);
    alice.sync().await;
    alice.opens(&mut keys).await;
    assert_eq!(alice.stands().await, stand(&["one, deleted"], 1, start));
}

/// An open community begins to ask for approval.
#[tokio::test]
async fn messages_from_before_the_channel_was_encrypted_are_fine() {
    let mut community = Community::new(false).await;
    let (alice, mut bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("open").await;
    let encryption = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let encryption = StateEvent::new("m.room.encryption", encryption);
    community.clock.advance(SECOND);
    community.service.send_state(&community.room, encryption).await.unwrap();
    let space = community.space.clone();
    (community.rule, bob.rule) = (
        KeyRule::Community { space: space.clone() },
        KeyRule::Community { space },
    );
    bob.sync().await;
    bob.says("closed").await;
    alice.sync().await;
    assert_eq!(
        alice.stands().await,
        stand(&["…", "open", "Encrypted", "closed"], 2, None)
    );
    alice.hear_of(&[&community.text("late", "bob")]).await;
    let shown = ["…", "open", "Encrypted", "closed", "late, NotEncrypted"];
    assert_eq!(alice.stands().await, stand(&shown, 3, None));

    // A new phone, which has none of the keys.
    let tablet = community.phone("alice").await;
    tablet.sync().await;
    tablet.channels.fetch_older(&community.room).await.unwrap();
    let shown = stand(&["open", "Encrypted", "KeyMissing"], 0, Some(Start::Beginning));
    assert_eq!(tablet.stands().await, shown);
}

/// The gap ends right where the encryption begins.
#[tokio::test]
async fn what_was_missing_before_the_encryption_is_fine() {
    let mut community = Community::new(false).await;
    let (alice, mut bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    bob.says("two").await;
    let encryption = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let encryption = StateEvent::new("m.room.encryption", encryption);
    community.clock.advance(SECOND);
    community.service.send_state(&community.room, encryption).await.unwrap();
    let space = community.space.clone();
    community.rule = KeyRule::Community { space };
    bob.rule = community.rule.clone();
    bob.sync().await;
    let mut closed = Vec::new();
    for body in 1..=9 {
        closed.push(body.to_string());
        bob.says(&body.to_string()).await;
    }
    alice.sync().await;
    let encrypted = [vec!["Encrypted".to_owned()], closed].concat();
    let (shown, ..) = alice.stands().await;
    assert_eq!(shown, [&["…", "one", "…"].map(str::to_owned)[..], &encrypted].concat());
    alice
        .channels
        .fill_gap(&community.room, &alice.gap_after("one").await)
        .await
        .unwrap();
    let (shown, ..) = alice.stands().await;
    assert_eq!(
        shown,
        [&["…", "one", "two"].map(str::to_owned)[..], &encrypted].concat()
    );
}
