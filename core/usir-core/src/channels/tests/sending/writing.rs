// SPDX-License-Identifier: AGPL-3.0-only

//! What the user can write, take back and send again.

use usir_dm::delivery::MAX_CONTENT_LEN;
use usir_types::archive::RecalledBy;
use usir_types::archive::codes::NOT_STORABLE;

use super::*;

impl Community {
    /// Another channel of the community, which `members` are in.
    async fn another_channel(&self, members: &[&str]) -> RoomId {
        let encrypted = matches!(self.rule, KeyRule::Community { .. });
        let origin = json!({ "v": 1, "space_id": self.space, "key": "other", "kind": "chat", "encrypted": encrypted });
        let room = CreateRoom {
            encrypted,
            creation_content: [("org.usir.origin".to_owned(), origin)].into_iter().collect(),
            ..CreateRoom::default()
        };
        let room = self.service.create_room(room).await.unwrap();
        for name in members {
            self.server.force_join(&room, &user(name)).unwrap();
        }
        room
    }
}

impl Phone {
    /// The number of a message, if it has one: the epoch, and the place in
    /// that.
    async fn number(&self, id: &MessageId) -> Option<(u64, u64)> {
        let number = self.message(id).await.content.get(NUMBER)?.clone();
        assert_eq!(number["v"], 1);
        Some((number["epoch"].as_u64().unwrap(), number["seq"].as_u64().unwrap()))
    }

    /// The archive gets a message of the user from a backup, in which it had
    /// not gone yet.
    async fn restores_own(&self, body: &str) -> MessageId {
        self.clock.advance(SECOND);
        let message = MessageRecord {
            conversation: self.conversation(),
            id: MessageId::new(format!("of the earlier phone: {body}")),
            sender: self.me.clone(),
            timestamp: self.clock.now(),
            event_id: None,
            content: text(body),
        };
        let id = message.id.clone();
        self.restores([message]).await;
        id
    }

    /// How far the own messages in `room` are.
    async fn on_their_way(&self, room: &RoomId) -> Vec<OutgoingState> {
        let all = self.channels.outgoing(room).next().await.unwrap();
        all.into_iter().map(|outgoing| outgoing.state).collect()
    }
}

#[tokio::test]
async fn whoever_writes_has_seen_what_is_there() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    bob.says("two").await;
    alice.sync().await;
    assert_eq!(alice.news().await, ["one", "two"]);
    alice.writes("three").await;
    assert_eq!(alice.news().await, [""; 0]);
    // What comes next is new, though it is in front of hers.
    bob.says("four").await;
    alice.sync().await;
    assert_eq!(alice.shows().await, ["one", "two", "four", "three (sending)"]);
    assert_eq!(alice.news().await, ["four"]);
    alice.writes("five").await;
    assert_eq!(alice.news().await, [""; 0]);

    // She sees all of the channel, of which the last message is her own.
    bob.says("six").await;
    alice.sync().await;
    let last = alice.messages().await.pop().unwrap();
    assert_eq!(last.content["body"], "five");
    alice.channels.mark_read(&community.room, &last.id).await.unwrap();
    assert_eq!(alice.news().await, [""; 0]);
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    assert_eq!(alice.stands().await.1, 0);
    let all = ["one", "two", "four", "six", "three", "five"];
    assert_eq!(alice.shows().await, all);
}

/// Nobody works on the channel any more then, and what is on the phone can be
/// read all the same.
#[tokio::test]
async fn what_waits_can_be_marked_as_seen_without_a_login() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = MessageId::of_event(&bob.says("one").await);
    alice.sync().await;
    alice.writes("two").await;
    let first = bob.says("three").await;
    alice.sync().await;
    // Many more than are read at once.
    let conversation = alice.conversation();
    let mut message = alice.message(&MessageId::of_event(&first)).await;
    let mut more = Vec::new();
    for number in 0..250 {
        message.timestamp = message.timestamp.saturating_add(Duration::from_millis(1));
        message.id = MessageId::new(format!("$more{number}"));
        message.event_id = Some(EventId::new(message.id.as_str()));
        more.push(Mutation::PutMessage(message.clone()));
    }
    more.push(Mutation::SetUnread {
        conversation,
        count: 251,
    });
    alice.archive.commit(more).await.unwrap();
    assert_eq!((alice.stands().await.1, alice.news().await.len()), (251, 251));

    let marks = async |message: &MessageId| mark_read(&*alice.archive, &alice.me, &alice.room, message).await;
    for (seen, left) in [
        (MessageId::new("$more19"), 230),
        // She scrolls up again.
        (one, 230),
        // Her own has no place yet: she has seen what is in front of it.
        (alice.messages().await.pop().unwrap().id, 0),
    ] {
        marks(&seen).await.unwrap();
        assert_eq!((alice.stands().await.1, alice.news().await.len()), (left as u32, left));
    }
    assert_eq!(
        marks(&MessageId::new("$nowhere")).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    // What comes with the next login is new.
    bob.says("four").await;
    alice.sync().await;
    assert_eq!(
        (alice.stands().await.1, alice.news().await),
        (1, vec!["four".to_owned()])
    );
}

#[tokio::test]
async fn a_message_that_never_left_goes_away_when_it_is_taken_back() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.sends_out().await, []);
    community.server.refuse_messages(None);
    community.network.set_reachable(false);
    let two = alice.writes("two").await;
    assert_eq!(alice.sends_out().await.len(), 1);
    let three = alice.writes("three").await;
    alice.writes("four").await;
    let left = [
        "one (M_FORBIDDEN)",
        "two (waiting)",
        "three (waiting)",
        "four (waiting)",
    ];
    assert_eq!(alice.shows().await, left);

    // What waits for the network, what was refused, and what waits for others.
    let ways: [(_, &[&str]); 3] = [
        (&two, &["one (M_FORBIDDEN)", "three (waiting)", "four (waiting)"]),
        (&one, &["three (waiting)", "four (waiting)"]),
        (&three, &["four (waiting)"]),
    ];
    for (id, left) in ways {
        alice.takes_back(id).await.unwrap();
        assert_eq!(alice.shows().await, left);
        assert_eq!(alice.takes_back(id).await.unwrap_err().kind, ErrorKind::NotFound);
        assert_eq!(alice.sends_again(id).await.unwrap_err().kind, ErrorKind::NotFound);
    }
    let alice = community.reopen(alice).await;
    community.network.set_reachable(true);
    alice.sync().await;
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["four"]);
    assert_eq!(community.has(&bob).await, ["four"]);

    let of_bob = MessageId::of_event(&bob.says("five").await);
    alice.sync().await;
    assert_eq!(alice.takes_back(&of_bob).await.unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(alice.shows().await, ["four", "five"]);
}

/// Whether the server has it, and whether the user still wants to say it,
/// nobody knows.
#[tokio::test]
async fn what_came_with_a_backup_waits_for_the_user() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.restores_own("one").await;
    let two = alice.restores_own("two").await;
    alice.restores_own("three").await;
    alice.writes("four").await;
    let of_a_backup = ["one (from a backup)", "two (from a backup)", "three (from a backup)"];
    assert_eq!(alice.shows().await, [&of_a_backup[..], &["four (sending)"]].concat());
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    let alice = community.reopen(alice).await;
    alice.sync().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, [&of_a_backup[..], &["four"]].concat());
    assert_eq!(community.has(&bob).await, ["four"]);

    alice.takes_back(&two).await.unwrap();
    alice.sends_again(&one).await.unwrap();
    assert_eq!(alice.shows().await, [of_a_backup[2], "four", "one (sending)"]);
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    assert_eq!(alice.shows().await, [of_a_backup[2], "four", "one"]);
    assert_eq!(alice.message(&one).await.id, one);
    assert_eq!(community.has(&bob).await, ["four", "one"]);
}

/// The earlier phone never heard whether the server has it.
#[tokio::test]
async fn what_was_taken_back_before_the_backup_does_not_go() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.restores_own("one").await;
    let mut message = alice.message(&one).await;
    message.recall(RecalledBy::Sender);
    let changes = vec![Mutation::PutMessage(message)];
    alice.archive.commit(changes).await.unwrap();
    alice.sends_again(&one).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["recalled by Sender"]);
    assert!(community.has(&bob).await.is_empty());
}

#[tokio::test]
async fn what_cannot_go_is_refused_at_once() {
    let community = Community::new(false).await;
    let alice = community.member("alice").await;
    let too_deep = (0..200).fold(json!(1), |inner, _| json!([inner]));
    let with = |field: &str, value: Value| {
        let mut content = text("hi");
        content[field] = value;
        content
    };
    let thread = json!({ "rel_type": "m.thread", "event_id": "$one", "key": "👍" });
    for (what, content) in [
        ("nothing", json!(null)),
        ("no object", json!("hi")),
        ("no kind", json!({ "body": "hi" })),
        ("an odd kind", json!({ "msgtype": 7, "body": "hi" })),
        ("too long", text(&"x".repeat(MAX_CONTENT_LEN))),
        ("a relation that says more", with("m.relates_to", thread)),
        ("too deep", with("more", too_deep.clone())),
    ] {
        let refused = alice.channels.send(&community.room, content).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::InvalidInput, "{what}");
        assert_eq!(refused.code == NOT_STORABLE, what == "too deep", "{what}");
    }
    for room in [RoomId::new("!nowhere"), community.space.clone()] {
        let refused = alice.channels.send(&room, text("hi")).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound, "{room}");
        assert!(
            alice
                .archive
                .conversation(&ConversationId::of_channel(&room))
                .await
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, [""; 0]);

    // As long as one can be, and with all that an answer has.
    let longest = "x".repeat(MAX_CONTENT_LEN - text("").to_string().len());
    let answer = with("m.relates_to", json!({ "m.in_reply_to": { "event_id": "$one" } }));
    for content in [text(&longest), answer] {
        let id = alice.channels.send(&community.room, content.clone()).await.unwrap();
        assert_eq!(alice.sends_out().await, []);
        alice.sync().await;
        let mut sent = alice.message(&id).await;
        sent.remove_marks();
        assert!(sent.content == content && sent.event_id.is_some());
    }
}

/// Nobody can pass off something else as what the phone notes itself.
#[tokio::test]
async fn what_the_phone_adds_does_not_come_from_outside() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let mut content = text("hi");
        content["org.usir.mentions"] = json!({ "v": 1, "users": [] });
        let mut with_more = content.clone();
        with_more[NUMBER] = json!({ "v": 1, "epoch": 1, "seq": 1 });
        with_more["org.usir.local"] = json!({ "sent_at": 1 });
        let id = alice.channels.send(&community.room, with_more).await.unwrap();
        assert_eq!(alice.message(&id).await.content, content);
        assert_eq!(alice.sends_out().await, []);
        bob.sync().await;
        let mut came = bob.messages().await.pop().unwrap();
        came.remove_marks();
        if encrypted {
            let epoch = alice.number(&id).await.unwrap().0;
            assert_ne!(epoch, 1);
            content[NUMBER] = json!({ "v": 1, "epoch": epoch, "seq": 1 });
        }
        assert_eq!(came.content, content);
    }
}

#[tokio::test]
async fn the_messages_of_an_encrypted_channel_are_numbered() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let one = alice.writes("one").await;
    let two = alice.writes("two").await;
    assert_eq!(alice.number(&one).await, None, "it gets one when it goes");
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.channels.inner.send_next(&community.room).await, Ok(true));
    community.server.refuse_messages(None);
    let (epoch, first) = alice.number(&one).await.unwrap();
    assert_eq!((first, alice.number(&two).await), (1, None));
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.number(&two).await, Some((epoch, 2)));

    // It goes on after a restart, and a message keeps its own.
    let alice = community.reopen(alice).await;
    alice.sync().await;
    let three = alice.writes("three").await;
    alice.sends_again(&one).await.unwrap();
    community.server.lose_answers_to_messages(true);
    assert_eq!(alice.sends_out().await.len(), 1);
    community.server.lose_answers_to_messages(false);
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["two", "three", "one"]);
    assert_eq!(alice.number(&three).await, Some((epoch, 3)));
    assert_eq!(alice.number(&one).await, Some((epoch, 1)));

    // Each login begins anew, whatever the clock says.
    let mut last = epoch;
    let mut alice = alice;
    for clock_goes_back in [false, true] {
        if clock_goes_back {
            community.clock.set(Timestamp::from_millis(1_000));
        }
        alice = community.log_in_again(alice).await;
        alice.sync().await;
        for seq in 1..3 {
            let id = alice.writes("more").await;
            assert_eq!(alice.sends_out().await, []);
            let (epoch, counted) = alice.number(&id).await.unwrap();
            assert_eq!(counted, seq);
            assert!(if seq == 1 { epoch > last } else { epoch == last });
            last = epoch;
        }
    }

    let community = Community::new(false).await;
    let alice = community.member("alice").await;
    let open = alice.writes("open").await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.number(&open).await, None);
}

/// An open community begins to ask for approval. From then on nothing goes
/// before somebody has said who gets the keys, however long that takes.
#[tokio::test]
async fn a_channel_can_turn_to_encryption_before_a_message_goes() {
    let community = Community::new(false).await;
    let (mut alice, mut bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    let encryption = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let encryption = StateEvent::new("m.room.encryption", encryption);
    community.service.send_state(&community.room, encryption).await.unwrap();
    alice.sync().await;
    for _ in 0..20 {
        let errors = alice.sends_out().await;
        let missing: Vec<_> = errors.iter().map(|error| error.code.as_str()).collect();
        assert_eq!(missing, [codes::KEY_RULE_MISSING]);
    }
    assert_eq!(alice.shows().await, ["Encrypted", "one (waiting)"]);

    let space = community.space.clone();
    alice.rule = KeyRule::Community { space };
    bob.rule = alice.rule.clone();
    alice.has_its_rule().await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&alice, &bob] {
        phone.sync().await;
        assert_eq!(phone.shows().await, ["Encrypted", "one"]);
    }
    assert!(alice.number(&one).await.is_some(), "it went encrypted");
}

/// Then the event itself never comes.
#[tokio::test]
async fn a_message_can_be_deleted_before_its_sender_hears_of_it() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    let two = alice.writes("two").await;
    assert_eq!(alice.sends_out().await, []);
    for id in [&one, &two] {
        let event = alice.message(id).await.event_id.unwrap();
        community.service.redact(&community.room, &event).await.unwrap();
        bob.says("really?").await;
    }
    alice.sync().await;
    let now = ["recalled by Operator", "really?", "recalled by Operator", "really?"];
    assert_eq!(alice.shows().await, now);
    for id in [&one, &two] {
        assert!(alice.message(id).await.marks().unplaced);
        // There is nothing to send any more.
        alice.sends_again(id).await.unwrap();
    }
    assert_eq!(alice.sends_out().await, []);
    // They stay there, although they went just now.
    bob.says("well").await;
    alice.sync().await;
    assert_eq!(alice.shows().await, [&now[..], &["well"]].concat());
    assert_eq!(community.has(&bob).await, ["really?", "really?", "well"]);
}

/// The phone keeps an encrypted one, where it was before it was deleted.
#[tokio::test]
async fn an_encrypted_message_can_be_deleted_before_its_sender_hears_of_it() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    let before = alice.message(&one).await;
    let event = before.event_id.clone().unwrap();
    community.clock.advance(SECOND);
    community.service.redact(&community.room, &event).await.unwrap();
    // What comes then is behind it, although it went only just now.
    let all = ["one, deleted", "really?", "well"];
    for (n, next) in [(1, all[1]), (2, all[2]), (3, "")] {
        alice.sync().await;
        assert_eq!(alice.shows().await, all[..n]);
        bob.says(next).await;
    }
    let now = alice.message(&one).await;
    assert!(now.marks().unplaced);
    assert_eq!(now.sent_at(), before.sent_at());
}

#[tokio::test]
async fn nobody_writes_into_a_channel_they_have_left() {
    for leaves_community in [false, true] {
        let community = Community::new(true).await;
        let alice = community.member("alice").await;
        let (room, why) = match leaves_community {
            true => (&community.space, codes::OUTSIDE_COMMUNITY),
            false => (&community.room, M_FORBIDDEN),
        };
        alice.matrix.leave(room).await.unwrap();
        alice.writes("one").await;
        assert_eq!(alice.sends_out().await, [], "nothing waits for another attempt");
        alice.sync().await;
        assert_eq!(alice.shows().await, [format!("one ({why})")]);
        assert_eq!(alice.told.lost.lock().unwrap().len(), 1);
    }
}

/// Nobody says any more who gets the keys of a channel that the account has
/// left, once the app was opened again. It may be back by then, so the first
/// sync decides. That of a new login does not know the channel at all.
#[tokio::test]
async fn nothing_waits_for_a_channel_that_was_left() {
    for (is_new, is_back) in [(false, false), (false, true), (true, false)] {
        let community = Community::new(true).await;
        let (mut alice, bob) = (community.member("alice").await, community.member("bob").await);
        let one = alice.writes("one").await;
        community.service.kick(&community.room, &alice.me, None).await.unwrap();
        alice = if is_new {
            community.log_in_again(alice).await
        } else {
            alice.sync().await;
            community.reopen(alice).await
        };
        for _ in 0..3 {
            let missing: Vec<_> = alice.sends_out().await.into_iter().map(|error| error.code).collect();
            assert_eq!(missing, [codes::KEY_RULE_MISSING]);
        }

        if is_back {
            community.server.force_join(&community.room, &alice.me).unwrap();
        }
        let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        alice.hear(&items).await;
        if is_back {
            alice.has_its_rule().await;
        }
        assert_eq!(alice.sends_out().await, [], "nothing waits for another attempt");
        let (how, there) = match is_back {
            true => ("one".to_owned(), vec!["one".to_owned()]),
            false => (format!("one ({M_FORBIDDEN})"), Vec::new()),
        };
        assert_eq!(alice.shows().await.last(), Some(&how));
        assert_eq!(community.has(&bob).await, there);
        if !is_back {
            alice.takes_back(&one).await.unwrap();
            assert_eq!(alice.shows().await, Vec::<String>::new());
            // The next one begins anew.
            alice.writes("two").await;
            assert_eq!(alice.shows().await, ["two (sending)"]);
        }
    }
}

#[tokio::test]
async fn each_channel_goes_on_by_itself() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let other = community.another_channel(&["alice"]).await;
    alice.sync().await;
    // Nobody has said yet who gets the keys of that one, however long that
    // takes.
    alice.channels.send(&other, text("there")).await.unwrap();
    for attempt in 1..20 {
        let errors = alice.sends_out().await;
        let missing: Vec<_> = errors.iter().map(|error| error.code.as_str()).collect();
        assert_eq!(missing, [codes::KEY_RULE_MISSING]);
        let state = match attempt {
            1 | 2 => OutgoingState::Sending,
            _ => OutgoingState::Waiting,
        };
        assert_eq!(alice.on_their_way(&other).await, [state]);
    }
    let mut sending = Box::pin(alice.channels.keep_sending(|| (), |(), _, _| pending()));
    assert_eq!(goes_on(&mut sending, 500).await, None);
    alice.channels.send(&community.room, text("here")).await.unwrap();
    assert_eq!(goes_on(&mut sending, 500).await, None);
    drop(sending);
    assert_eq!(alice.on_their_way(&community.room).await, []);
    assert_eq!(alice.on_their_way(&other).await, [OutgoingState::Waiting]);
    alice.matrix.set_key_rule(&other, alice.rule.clone()).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.on_their_way(&other).await, []);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["here"]);
}
