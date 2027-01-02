// SPDX-License-Identifier: AGPL-3.0-only

//! Messages that are taken back when the server has them or may have them, and
//! those that the owner and the admins delete. In an encrypted channel whoever
//! does that tells the others with a notice that nobody gets to see.

use std::collections::BTreeMap;
use std::future::ready;
use std::slice;

use usir_media::content::file_of;
use usir_types::archive::RecalledBy;
use usir_types::matrix::codes::OUTSIDE_COMMUNITY;

use super::super::super::queue::Tries;
use super::super::super::recalls::{RECALL, empty_notice};
use super::super::super::stamp::stamp;
use super::super::keys::{numbered, opened};
use super::files::bytes;
use super::*;

const NOTHING: [&str; 0] = [];

fn levels(admins: &[&str]) -> StateEvent {
    let admins: BTreeMap<_, _> = admins.iter().map(|admin| (user(admin), 50)).collect();
    let levels = json!({ "users": admins, "users_default": 0 });
    StateEvent::new("m.room.power_levels", levels)
}

impl Community {
    /// With `admins`, who can delete the messages of others.
    pub(super) async fn with_admins(encrypted: bool, admins: &[&str]) -> Self {
        Self::with(encrypted, "chat", vec![levels(admins)]).await
    }

    /// From now on `admins` can, and nobody else.
    pub(super) async fn has_admins(&self, admins: &[&str]) {
        let changed = self.service.send_state(&self.room, levels(admins)).await;
        changed.unwrap();
    }

    /// The notices in the channel, as the server has them for `reader`.
    pub(super) fn notices(&self, reader: &Phone) -> Vec<RoomEvent> {
        let all = self.server.everything_in(&self.room, &reader.matrix).unwrap();
        all.into_iter().filter(|event| event.event_type == RECALL).collect()
    }
}

impl Phone {
    /// What there is still to do about messages on their way and those that
    /// were taken back, by what the records of that are called.
    async fn still_to_do(&self) -> Vec<&'static str> {
        let mut to_do = Vec::new();
        for kind in ["back", "out", "was"] {
            let records = self.archive.records("channel", &format!("{kind}/")).await.unwrap();
            to_do.extend(records.iter().map(|_| kind));
        }
        to_do
    }

    /// Sends a notice that says `more` than all of them do.
    async fn sends_notice(&self, more: Value) -> EventId {
        let mut notice = empty_notice(&self.room).unwrap();
        for (name, value) in more.as_object().unwrap() {
            notice[name] = value.clone();
        }
        self.clock.advance(SECOND);
        self.matrix.send_message(&self.room, RECALL, notice).await.unwrap()
    }

    /// As [`Self::sends_out`], but what has failed goes again at once.
    async fn insists(&self) -> Vec<UsirError> {
        let errors = Mutex::new(Vec::new());
        let pause = |(), error, _| {
            errors.lock().unwrap().push(error);
            ready(())
        };
        let sending = self.channels.keep_sending(|| (), pause);
        assert_eq!(goes_on(&mut Box::pin(sending), 500).await, None);
        errors.into_inner().unwrap()
    }

    async fn deletes(&self, id: &MessageId) -> Result<()> {
        self.channels.delete(&self.room, id).await
    }

    /// The server deletes what the user has taken back, and before the others
    /// hear of that the phone is left alone.
    async fn has_it_deleted(&self) {
        let (inner, mut tries) = (&self.channels.inner, Tries::default());
        assert!(inner.recall_next(&self.room, &mut tries).await.unwrap());
        assert_eq!(self.still_to_do().await, ["back"]);
    }

    /// How often the server has refused something for good.
    fn refusals(&self) -> usize {
        self.told.lost.lock().unwrap().len()
    }

    /// The message here that is `event`.
    async fn shown_as(&self, event: &EventId) -> MessageRecord {
        let message = self.archive.message_of_event(&self.conversation(), event).await;
        message.unwrap().expect("the phone has it")
    }

    async fn event_of(&self, id: &MessageId) -> EventId {
        self.message(id).await.event_id.expect("the server has it")
    }
}

/// It is gone from the phone of the user at once, and from those of the others
/// when the server can be reached.
#[tokio::test]
async fn a_message_that_is_taken_back_goes_from_all_phones() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let one = alice.writes("one").await;
        alice.writes("two").await;
        assert_eq!(alice.sends_out().await, []);
        for phone in [&alice, &bob] {
            phone.sync().await;
            assert_eq!(phone.shows().await, ["one", "two"]);
        }
        let (event, stamp) = (alice.event_of(&one).await, alice.message(&one).await.marks().stamp);
        assert_eq!(bob.stands().await.1, 2);

        community.network.set_reachable(false);
        for _ in 0..2 {
            alice.takes_back(&one).await.unwrap();
            assert_eq!(alice.shows().await, ["recalled by Sender", "two"]);
            assert_eq!(alice.still_to_do().await, ["back", "was"]);
        }
        assert_eq!(alice.sends_out().await.len(), 1);
        assert_eq!(alice.sends_again(&one).await, Ok(()));
        let alice = community.reopen(alice).await;
        community.network.set_reachable(true);
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        assert_eq!(community.has(&bob).await, ["two"]);

        let activity = async || {
            let kept = bob.archive.conversation(&bob.conversation()).await.unwrap();
            kept.unwrap().last_activity
        };
        let before = activity().await;
        for phone in [&alice, &bob] {
            phone.sync().await;
            assert_eq!(phone.shows().await, ["recalled by Sender", "two"]);
        }
        assert_eq!((bob.stands().await.1, activity().await), (1, before));

        // Who has never seen it hears that there was something, and no more.
        let mut notices = community.notices(&bob);
        assert_eq!(notices.len(), usize::from(encrypted));
        if let Some(notice) = notices.pop() {
            let mut says = empty_notice(&community.room).unwrap();
            says["event_id"] = json!(event);
            says["stamp"] = json!(stamp.unwrap());
            assert_eq!(notice.content, says);
        }
    }
}

/// Nobody hears of a message that never got there, and one that did goes from
/// there.
#[tokio::test]
async fn a_message_that_may_be_there_can_be_taken_back() {
    for encrypted in [false, true] {
        for arrives in [false, true] {
            let community = Community::new(encrypted).await;
            let (alice, bob) = (community.member("alice").await, community.member("bob").await);
            match arrives {
                true => community.server.lose_answers_to_messages(true),
                false => community.server.refuse_messages(Some(unwell())),
            }
            let one = alice.writes("one").await;
            assert_eq!(alice.sends_out().await.len(), 1);
            bob.sync().await;
            let arrived: &[&str] = if arrives { &["one"] } else { &[] };
            assert_eq!(bob.shows().await, arrived);

            alice.takes_back(&one).await.unwrap();
            assert_eq!(alice.shows().await, ["recalled by Sender"]);
            assert_eq!(alice.sends_out().await.len(), 1);
            let alice = community.reopen(alice).await;
            alice.has_its_rule().await;
            assert_eq!(alice.shows().await, ["recalled by Sender"]);
            community.server.lose_answers_to_messages(false);
            community.server.refuse_messages(None);
            assert_eq!(alice.sends_out().await, []);
            assert_eq!(alice.still_to_do().await, ["back"]);

            // After a sync the phone looks at what the server says it is.
            alice.sync().await;
            assert_eq!(alice.sends_out().await, []);
            assert_eq!(alice.still_to_do().await, NOTHING);
            let left: &[&str] = if arrives { &["recalled by Sender"] } else { &[] };
            assert_eq!(community.has(&bob).await, NOTHING);
            for phone in [&alice, &bob] {
                phone.sync().await;
                assert_eq!(phone.shows().await, left, "{encrypted}, {arrives}");
                assert_eq!(phone.stands().await.1, 0);
            }
        }
    }
}

/// While the phone waits for the answer, at each moment in turn.
#[tokio::test]
async fn a_message_can_be_taken_back_while_it_goes() {
    for encrypted in [false, true] {
        for refusal in [None, Some(forbidden()), Some(unwell())] {
            let left: &[&str] = if refusal.is_none() {
                &["recalled by Sender"]
            } else {
                &[]
            };
            for steps in 0.. {
                let community = Community::new(encrypted).await;
                let (alice, bob) = (community.member("alice").await, community.member("bob").await);
                let one = alice.writes("one").await;
                community.server.refuse_messages(refusal.clone());
                alice.archive.take_turns();
                let mut sending = Box::pin(alice.channels.inner.send_next(&alice.room));
                let has_ended = goes_on(&mut sending, steps).await.is_some();
                match has_ended {
                    true => alice.takes_back(&one).await.unwrap(),
                    false => tokio::join!(sending, alice.takes_back(&one)).1.unwrap(),
                }
                community.server.refuse_messages(None);
                bob.sync().await;
                alice.sync().await;
                assert_eq!(alice.sends_out().await, []);
                assert_eq!(alice.still_to_do().await, NOTHING);
                assert_eq!(community.has(&bob).await, NOTHING);
                for phone in [&alice, &bob] {
                    phone.sync().await;
                    assert_eq!(phone.shows().await, left, "{refusal:?} after {steps} steps");
                }
                if has_ended {
                    assert!(steps > 5, "{steps}");
                    break;
                }
            }
        }
    }
}

/// With which key the server got it, the answer to a second attempt does not
/// say.
#[tokio::test]
async fn a_message_can_be_taken_back_while_it_goes_once_more() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    community.server.lose_answers_to_messages(true);
    assert_eq!(alice.sends_out().await.len(), 1);
    community.server.lose_answers_to_messages(false);
    bob.sync().await;
    assert_eq!(bob.shows().await, ["one"]);

    community.server.hold_answers_to_messages(true);
    let mut sending = Box::pin(alice.channels.inner.send_next(&alice.room));
    assert!(goes_on(&mut sending, 50).await.is_none());
    alice.takes_back(&one).await.unwrap();
    community.server.hold_answers_to_messages(false);
    sending.await.unwrap();
    alice.sync().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.still_to_do().await, NOTHING);
    assert_eq!(community.has(&bob).await, NOTHING);
    for phone in [&alice, &bob] {
        phone.sync().await;
        assert_eq!(phone.shows().await, ["recalled by Sender"]);
    }
}

/// That everybody hears of one can wait until no server has any.
#[tokio::test]
async fn what_the_server_still_has_goes_first() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let ids = [alice.writes("one").await, alice.writes("two").await];
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    for id in &ids {
        alice.takes_back(id).await.unwrap();
    }
    let mut stood = Vec::new();
    loop {
        stood.push((community.has(&bob).await.len(), community.notices(&bob).len()));
        let mut tries = Tries::default();
        if !alice.channels.inner.recall_next(&alice.room, &mut tries).await.unwrap() {
            break;
        }
    }
    assert_eq!(stood, [(2, 0), (1, 0), (0, 0), (0, 1), (0, 2)]);
}

/// The app can end at any time. What the server has deleted by then is taken
/// back here as well.
#[tokio::test]
async fn the_server_deletes_only_what_is_taken_back_here() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    alice.archive.take_turns();
    let mut sending = Box::pin(alice.channels.keep_sending(|| (), |(), _, _| pending()));
    let mut back = Box::pin(alice.takes_back(&one));
    let mut is_over = false;
    while community.has(&bob).await != NOTHING {
        assert!(!is_over, "nothing goes to the server");
        is_over = goes_on(&mut back, 1).await.is_some();
        assert_eq!(goes_on(&mut sending, 20).await, None);
    }
    assert_eq!(alice.message(&one).await.recalled_by(), Some(RecalledBy::Sender));
}

/// A sync brings it before the phone has asked once more. The server says
/// which one it is, or else its number does.
#[tokio::test]
async fn a_sync_can_say_that_a_message_is_there_that_was_taken_back() {
    for (encrypted, is_named) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        community.server.lose_answers_to_messages(true);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        bob.sync().await;
        alice.takes_back(&one).await.unwrap();

        let mut items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        for item in &mut items {
            if let SyncItem::Timeline(event) = item
                && event.sent_as.is_some()
            {
                // Something else that the server gives out for it.
                let mut other = event.clone();
                other.event_id = EventId::new("$other");
                other.content = text("other");
                alice.hear_of(&[&other]).await;
                assert_eq!(alice.still_to_do().await, ["out"]);
                event.sent_as.take_if(|_| !is_named);
            }
        }
        alice.hear(&items).await;
        let is_known = encrypted || is_named;
        let to_do: &[&str] = if is_known { &["back", "was"] } else { &["out"] };
        assert_eq!(alice.still_to_do().await, to_do);
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        assert_eq!(community.has(&bob).await, NOTHING);
        for (phone, left) in [
            (&alice, &["other", "recalled by Sender"][..]),
            (&bob, &["recalled by Sender"]),
        ] {
            phone.sync().await;
            assert_eq!(phone.shows().await, left, "{encrypted}, {is_named}");
        }
    }
}

/// Which event the message has become, only the server says. When it names
/// another one, that stays, and nobody hears that it was taken back.
#[tokio::test]
async fn the_server_cannot_have_the_user_delete_another_message() {
    for (encrypted, is_here) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let tablet = community.phone("alice").await;
        tablet.sync().await;
        let other = tablet.says("other").await;
        if is_here {
            alice.sync().await;
        }
        community.server.refuse_messages(Some(unwell()));
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        alice.takes_back(&one).await.unwrap();

        community.server.refuse_messages(None);
        community.server.name_in_answers(Some(other));
        let errors = alice.insists().await;
        assert!(!errors.is_empty());
        assert!(
            errors.iter().all(|error| error.kind == ErrorKind::Internal),
            "{errors:?}"
        );
        // One that this phone has already it does not take for the message.
        let left: &[&str] = if is_here { &["out"] } else { &[] };
        assert_eq!(alice.still_to_do().await, left, "{encrypted}, {is_here}");
        assert_eq!(alice.shows().await.last().unwrap(), "recalled by Sender");
        assert_eq!(community.has(&bob).await, ["other"]);
        let nothing = empty_notice(&community.room).unwrap();
        let notices = community.notices(&bob);
        assert!(notices.iter().all(|notice| notice.content == nothing), "{notices:?}");
    }
}

/// The same when the server has said that before the user takes the message
/// back. When it was right, the others still have to hear which one it was,
/// and with which key it was encrypted only the event says.
#[tokio::test]
async fn the_phone_looks_first_at_what_only_the_server_says() {
    for is_right in [true, false] {
        let community = Community::new(true).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let tablet = community.phone("alice").await;
        tablet.sync().await;
        let other = tablet.says("other").await;

        community.server.lose_answers_to_messages(true);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        if !is_right {
            community.server.name_in_answers(Some(other));
        }
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.message(&one).await.marks().stamp, None);
        bob.sync().await;
        assert_eq!(bob.shows().await, ["other, UnknownDevice", "one"]);

        alice.takes_back(&one).await.unwrap();
        let errors = alice.insists().await;
        assert_eq!(errors.is_empty(), is_right, "{errors:?}");
        assert!(errors.iter().all(|error| error.kind == ErrorKind::Internal));
        let (there, left, own): (&[&str], _, _) = match is_right {
            true => (&["other"], "recalled by Sender", "recalled by Sender"),
            false => (&["other", "one"], "one", "one (not recalled)"),
        };
        assert_eq!(community.has(&bob).await, there);
        bob.sync().await;
        assert_eq!(bob.shows().await, ["other, UnknownDevice", left]);
        assert_eq!(alice.shows().await, [own]);
    }
}

/// The server says which event a message is. If a notice went by that, the
/// server could choose which one it takes back.
#[tokio::test]
async fn a_notice_takes_back_the_message_with_its_stamp() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let mut written = Vec::new();
    for body in ["one", "two", "three"] {
        written.push(alice.writes(body).await);
    }
    assert_eq!(alice.sends_out().await, []);
    for phone in [&alice, &bob] {
        phone.sync().await;
    }
    let one = alice.event_of(&written[0]).await;
    for says_too_little in [
        json!({ "event_id": one }),
        json!({ "event_id": one, "stamp": "another" }),
        json!({ "event_id": one, "stamp": 7 }),
        json!({ "stamp": "another" }),
        json!({}),
    ] {
        alice.sends_notice(says_too_little).await;
    }
    bob.sync().await;
    assert_eq!(bob.shows().await, ["one", "two", "three"]);

    let stamp = alice.message(&written[1]).await.marks().stamp;
    let three = alice.event_of(&written[2]).await;
    alice.sends_notice(json!({ "event_id": three, "stamp": stamp })).await;
    bob.sync().await;
    assert_eq!(bob.shows().await, ["one", "recalled by Sender", "three"]);

    // One of another app has none.
    let four = alice.says("four").await;
    alice.sends_notice(json!({ "event_id": four, "stamp": stamp })).await;
    bob.sync().await;
    assert_eq!(bob.shows().await, ["one", "recalled by Sender", "three", "four"]);
    // What a later version adds changes nothing.
    alice.sends_notice(json!({ "event_id": four, "v": 2, "more": 1 })).await;
    bob.sync().await;
    let left = ["one", "recalled by Sender", "three", "recalled by Sender"];
    assert_eq!(bob.shows().await, left);
    assert_eq!(bob.stands().await.1, 2);
}

/// The server can give out an encrypted message again as another event.
#[tokio::test]
async fn a_copy_of_what_was_taken_back_goes_as_well() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    let one = alice.event_of(&one).await;
    let copies = [(); 2].map(|()| community.server.replay_message(&community.room, &one).unwrap());
    let mut events = Vec::new();
    for event in [&one, &copies[0], &copies[1]] {
        events.push(bob.matrix.event(&community.room, event).await.unwrap());
    }
    // Bob gets nothing but a copy, and Carol one after she has heard that the
    // message was taken back.
    bob.hear_of(&[&events[1]]).await;
    carol.hear_of(&[&events[0]]).await;
    for phone in [&alice, &bob, &carol] {
        assert_eq!(phone.shows().await, ["one"]);
    }
    alice.takes_back(&MessageId::of_event(&one)).await.unwrap_err();
    let id = alice.shown_as(&one).await.id;
    alice.takes_back(&id).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    let notice = community.notices(&bob).pop().unwrap();
    for phone in [&bob, &carol] {
        phone.hear_of(&[&notice]).await;
        phone.hear_of(&[&events[2]]).await;
        assert_eq!(phone.shows().await, ["recalled by Sender"]);
        assert_eq!(phone.stands().await.1, 0);
    }
}

/// A copy came first, and the key for all of it at the end. So the message
/// goes, and stays away although the notice names it.
#[tokio::test]
async fn what_was_taken_back_shows_only_once() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.server.delay_room_keys(&community.room, &bob.me).unwrap();
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    let (event, stamp) = (alice.event_of(&one).await, alice.message(&one).await.marks().stamp);
    let copy = community.server.replay_message(&community.room, &event).unwrap();
    let notice = json!({ "event_id": event, "stamp": stamp });
    let notice = alice.sends_notice(notice).await;
    for event in [&copy, &event, &notice] {
        let event = bob.matrix.event(&community.room, event).await.unwrap();
        assert_eq!(event.encryption, EventEncryption::UnableToDecrypt);
        bob.hear_of(&[&event]).await;
    }
    assert_eq!(bob.shows().await, ["KeyMissing"; 2]);
    let mut keys = bob.matrix.room_keys();
    community.server.deliver_room_keys(&community.room, &bob.me).unwrap();
    bob.opens(&mut keys).await;
    assert_eq!(bob.shows().await, ["recalled by Sender"]);
    assert_eq!(bob.stands().await.1, 0);
}

/// In a gap a message can go that the user had not seen, and be before one that
/// they wrote on another device: two reasons for it to count no more.
#[tokio::test]
async fn what_goes_from_a_gap_is_counted_out_once() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let zero = bob.says("zero").await;
    alice.sync().await;
    bob.matrix.redact(&community.room, &zero).await.unwrap();
    let tablet = community.phone("alice").await;
    tablet.sync().await;
    tablet.says("mine").await;
    for body in 1..=11 {
        bob.says(&body.to_string()).await;
    }
    alice.sync().await;
    let (shown, unread, _) = alice.stands().await;
    assert_eq!(shown[..4], ["…", "zero", "…", "2"]);
    assert_eq!((shown.len(), unread), (13, 11));

    let gap = alice.gap_after("zero").await;
    alice.fills(&gap).await;
    let (shown, unread, _) = alice.stands().await;
    assert_eq!(shown[..4], ["…", "recalled by Sender", "mine", "1"]);
    assert_eq!((shown.len(), unread), (14, 11));
    assert_eq!(alice.news().await.len(), 11);
}

/// The server deletes it. In an encrypted channel the phones that have it
/// already hear from the admin.
#[tokio::test]
async fn an_admin_can_delete_the_message_of_somebody_else() {
    for encrypted in [false, true] {
        let community = Community::with_admins(encrypted, &["carol"]).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let carol = community.member("carol").await;
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        let id = MessageId::of_event(&alice.event_of(&one).await);
        for phone in [&bob, &carol] {
            phone.sync().await;
        }
        assert_eq!(bob.deletes(&id).await.unwrap_err().kind, ErrorKind::Forbidden);
        community.network.set_reachable(false);
        assert_eq!(carol.deletes(&id).await.unwrap_err().kind, ErrorKind::Network);
        community.network.set_reachable(true);
        for phone in [&bob, &carol] {
            assert_eq!(phone.shows().await, ["one"]);
            assert_eq!(phone.still_to_do().await, NOTHING);
        }
        assert_eq!(community.has(&bob).await, ["one"]);

        for _ in 0..2 {
            carol.deletes(&id).await.unwrap();
            assert_eq!(carol.shows().await, ["recalled by Admin"]);
            // For the second time there is nothing to ask the server.
            community.network.set_reachable(false);
        }
        community.network.set_reachable(true);
        assert_eq!(community.has(&bob).await, NOTHING);
        let to_do: &[&str] = if encrypted { &["back"] } else { &[] };
        assert_eq!(carol.still_to_do().await, to_do);
        assert_eq!(carol.sends_out().await, []);
        assert_eq!(carol.still_to_do().await, NOTHING);
        bob.says("two").await;
        // Alice's phone has not heard yet where hers is, and never will.
        for shown in [
            &["recalled by Admin", "two"][..],
            &["recalled by Admin", "two", "three"],
        ] {
            for phone in [&alice, &bob, &carol] {
                phone.sync().await;
                assert_eq!(phone.shows().await, shown);
            }
            assert!(alice.message(&one).await.marks().unplaced);
            bob.says("three").await;
        }
        assert_eq!(bob.stands().await.1, 0);
        let notices = community.notices(&bob);
        let of: Vec<_> = notices.iter().map(|notice| notice.content["sender"].clone()).collect();
        let expected: &[Value] = if encrypted { &[json!(alice.me)] } else { &[] };
        assert_eq!(of, expected);
    }
}

/// The phone that wrote it can still be without the answer of the server when
/// it hears of that, or has the answer to a second attempt, which does not say
/// with which key the server has it. The admin can be none any more by then,
/// and the server can have refused an attempt in between, so that it only goes
/// when the user wants it to.
#[tokio::test]
async fn an_admin_can_delete_what_had_no_answer() {
    for case in 0..32 {
        let bits = [1, 2, 4, 8, 16].map(|bit| case & bit != 0);
        let [encrypted, hears_first, is_opened_again, is_dismissed, is_refused] = bits;
        let community = Community::with_admins(encrypted, &["carol"]).await;
        let (mut alice, carol) = (community.member("alice").await, community.member("carol").await);
        let one = alice.writes("one").await;
        community.server.lose_answers_to_messages(true);
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        carol.sync().await;
        assert_eq!(carol.shows().await, ["one"]);
        let message = carol.messages().await.pop().unwrap();
        carol.deletes(&message.id).await.unwrap();
        assert_eq!(carol.sends_out().await, []);
        if is_dismissed {
            community.has_admins(&[]).await;
        }
        carol.says("two").await;

        if is_opened_again {
            alice = community.reopen(alice).await;
            alice.has_its_rule().await;
        }
        if hears_first {
            alice.sync().await;
        }
        if is_refused {
            community.server.refuse_messages(Some(forbidden()));
            assert_eq!(alice.sends_out().await, []);
            community.server.refuse_messages(None);
            alice.channels.send_again(&community.room, &one).await.unwrap();
        }
        assert_eq!(alice.sends_out().await, []);
        carol.says("three").await;
        alice.sync().await;
        let gone = alice.shows().await;
        let what = format!("{bits:?}");
        assert_eq!(gone, ["recalled by Admin", "two", "three"], "{what}");
        assert_eq!(alice.still_to_do().await, NOTHING);
        assert_eq!(alice.event_of(&one).await, message.event_id.unwrap());
        assert!(alice.message(&one).await.marks().unplaced, "{what}");
    }
}

/// Nobody has to keep them any more.
#[tokio::test]
async fn the_files_of_what_an_admin_deleted_go_as_well() {
    for (encrypted, hears_first) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::with_admins(encrypted, &["carol"]).await;
        let (alice, carol) = (community.member("alice").await, community.member("carol").await);
        community.server.lose_answers_to_messages(true);
        let id = alice.sends_file("plan.pdf", 1000).await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        assert!(community.used(&alice).await > 0);
        carol.sync().await;
        let message = carol.messages().await.pop().unwrap();
        carol.deletes(&message.id).await.unwrap();
        assert_eq!(carol.sends_out().await, []);

        if hears_first {
            alice.sync().await;
        }
        assert_eq!(alice.sends_out().await, []);
        alice.sync().await;
        assert_eq!(alice.shows().await, ["recalled by Admin"]);
        let chat = alice.conversation();
        assert_eq!(alice.archive.files_of(&chat, &[id]).await.unwrap(), []);
        for _ in 0..2 {
            alice.media.settle_all().await.unwrap();
        }
        assert_eq!(alice.archive.noted_files("media").await.unwrap(), []);
        if !hears_first {
            // The phone could not say any more which event shows it, and the
            // server waits a day for that.
            community.clock.advance(DAY * 2);
        }
        assert_eq!(community.used(&alice).await, 0, "{encrypted}, {hears_first}");
    }
}

/// The operator can, too. In an encrypted channel the message says so from
/// then on.
#[tokio::test]
async fn an_operator_can_delete_what_had_no_answer() {
    for (encrypted, hears_first) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        alice.writes("one").await;
        community.server.lose_answers_to_messages(true);
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        bob.sync().await;
        let event = bob.messages().await.pop().unwrap().event_id.unwrap();
        community.service.redact(&community.room, &event).await.unwrap();

        if hears_first {
            alice.sync().await;
            assert_eq!(alice.shows().await, ["one (waiting)"]);
        }
        assert_eq!(alice.sends_out().await, []);
        alice.sync().await;
        let expected = if encrypted {
            "one, deleted"
        } else {
            "recalled by Operator"
        };
        assert_eq!(alice.shows().await, [expected], "{hears_first}");
        assert_eq!(alice.still_to_do().await, NOTHING);
    }
}

/// What only the server says of an own message counts as little before the
/// answer as after that, and so does what somebody says who may not delete it.
#[tokio::test]
async fn nobody_else_takes_back_what_had_no_answer() {
    for hears_first in [false, true] {
        let community = Community::with_admins(true, &["carol"]).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let one = alice.writes("one").await;
        community.server.lose_answers_to_messages(true);
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        bob.sync().await;
        let message = bob.messages().await.pop().unwrap();
        let (stamp, event) = (message.marks().stamp, message.event_id.unwrap());
        let deletion = json!({ "redacts": event });
        let deletion = community.event("deletion", "carol", "m.room.redaction", deletion);
        // As if it was of bob, who can take back his own, and as it is.
        let claim = json!({ "event_id": event, "stamp": stamp });
        bob.sends_notice(claim).await;
        let claim = json!({ "event_id": event, "stamp": stamp, "sender": alice.me });
        bob.sends_notice(claim).await;

        if !hears_first {
            assert_eq!(alice.sends_out().await, []);
        }
        // The server keeps the message itself back.
        let mut items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        items.retain(|item| !matches!(item, SyncItem::Timeline(news) if news.event_id == event));
        alice.hear_of(&[&deletion]).await;
        alice.hear(&items).await;
        let now = if hears_first { "one (waiting)" } else { "one" };
        assert_eq!(alice.shows().await, [now]);
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.shows().await, ["one"]);
        assert_eq!(alice.event_of(&one).await, event);
        // By now it knows with which key the server has it.
        assert_eq!(alice.message(&one).await.marks().stamp, stamp);
    }
}

/// The notice of an admin can name the event of somebody else, which has not
/// come yet. That shows nevertheless.
#[tokio::test]
async fn a_notice_does_not_hide_another_message() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let one = alice.writes("one").await;
    community.server.lose_answers_to_messages(true);
    assert_eq!(alice.sends_out().await.len(), 1);
    community.server.lose_answers_to_messages(false);
    carol.sync().await;
    let message = carol.messages().await.pop().unwrap();
    let (stamp, event) = (message.marks().stamp, message.event_id.unwrap());
    let two = bob.says("two").await;
    let notice = json!({ "event_id": two, "stamp": stamp, "sender": alice.me });
    let notice = carol.sends_notice(notice).await;

    // That comes first, and the message itself last.
    let is = |item: &SyncItem, event: &EventId| matches!(item, SyncItem::Timeline(news) if news.event_id == *event);
    let mut items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    items.sort_by_key(|item| (is(item, &event), !is(item, &notice)));
    let (last, others) = items.split_last().unwrap();
    assert!(is(last, &event) && is(&others[0], &notice));
    alice.hear(others).await;
    assert_eq!(alice.stands().await.0, ["recalled by Admin", "two"]);
    assert_eq!(alice.message(&one).await.event_id, None);
    // It is known by its stamp.
    alice.hear(slice::from_ref(last)).await;
    assert_eq!(alice.stands().await.0, ["recalled by Admin", "two"]);
}

/// A message that the phone has seen with one of its keys is not what has its
/// number with another.
#[tokio::test]
async fn only_what_has_no_stamp_is_looked_for_among_the_keys() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    // He does not get what comes next, and so that has a new key.
    bob.matrix.leave(&community.room).await.unwrap();
    alice.writes("two").await;
    assert_eq!(alice.sends_out().await, []);

    let message = alice.message(&one).await;
    let keys = alice.matrix.own_room_keys(&community.room).await.unwrap();
    let stamps = keys.iter().filter_map(|key| stamp(key, &message.content));
    let others: Vec<String> = stamps
        .filter(|its| message.marks().stamp.as_ref() != Some(its))
        .collect();
    assert_eq!((keys.len(), others.len()), (2, 1));
    let notice = json!({ "event_id": message.event_id, "stamp": others[0], "sender": alice.me });
    carol.sends_notice(notice).await;
    alice.sync().await;
    assert_eq!(alice.message(&one).await.recalled_by(), None);
}

/// Everybody can send a notice. It counts for messages of its sender, and for
/// all when the sender may delete them and says whose it is.
#[tokio::test]
async fn nobody_else_can_take_a_message_back() {
    for (encrypted, all_may) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::with_admins(encrypted, &["carol"]).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let carol = community.member("carol").await;
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        let (event, stamp) = (alice.event_of(&one).await, alice.message(&one).await.marks().stamp);
        let of = |sender: Option<&Phone>| {
            let mut notice = json!({ "event_id": event });
            if let Some(stamp) = &stamp {
                notice["stamp"] = json!(stamp);
            }
            if let Some(sender) = sender {
                notice["sender"] = json!(sender.me);
            }
            notice
        };
        let set_levels = async |users: Value, others: i64| {
            let levels = json!({ "users": users, "users_default": others });
            let levels = StateEvent::new("m.room.power_levels", levels);
            community.service.send_state(&community.room, levels).await.unwrap();
        };
        for (sender, of_whom) in [(&bob, None), (&bob, Some(&alice)), (&carol, None), (&carol, Some(&bob))] {
            sender.sends_notice(of(of_whom)).await;
        }
        for phone in [&alice, &bob] {
            phone.sync().await;
        }
        set_levels(json!({ carol.me.as_str(): 49 }), 50).await;
        carol.sends_notice(of(Some(&alice))).await;
        // One from before there were versions, and one of nothing that this
        // app knows.
        let odd = json!({ "v": 0, "event_id": event, "stamp": stamp });
        alice.sends_notice(odd).await;
        for phone in [&alice, &bob] {
            phone.sync().await;
            assert_eq!(phone.shows().await, ["one"]);
        }
        match all_may {
            true => set_levels(json!({}), 50).await,
            false => set_levels(json!({ carol.me.as_str(): 50 }), 0).await,
        }
        carol.sends_notice(of(Some(&alice))).await;
        for phone in [&alice, &bob] {
            phone.sync().await;
            assert_eq!(phone.shows().await, ["recalled by Admin"]);
        }
    }
}

/// A phone can hear of it much later, when the admin is none any more. The
/// server says that it was them, which it says before the notice comes or after
/// that.
#[tokio::test]
async fn what_a_former_admin_deleted_goes_as_well() {
    for notice_first in [false, true] {
        let community = Community::with_admins(true, &["carol"]).await;
        let (alice, mut bob) = (community.member("alice").await, community.member("bob").await);
        let (carol, dave) = (community.member("carol").await, community.member("dave").await);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        for phone in [&bob, &carol] {
            phone.sync().await;
        }
        let (event, stamp) = (alice.event_of(&one).await, alice.message(&one).await.marks().stamp);
        // Dave never was one, and says that he did it.
        let claim = json!({ "event_id": event, "stamp": stamp, "sender": alice.me });
        dave.sends_notice(claim).await;
        carol.deletes(&MessageId::of_event(&event)).await.unwrap();
        assert_eq!(carol.sends_out().await, []);
        community.has_admins(&[]).await;

        let mut items = bob.matrix.sync_once(Duration::ZERO).await.unwrap();
        let is = |item: &SyncItem, event_type: &str, sender: &Phone| match item {
            SyncItem::Timeline(event) => event.event_type == event_type && event.sender == sender.me,
            _ => false,
        };
        let halves = ["m.room.redaction", RECALL].map(|event_type| {
            let at = items.iter().position(|item| is(item, event_type, &carol));
            items.remove(at.expect("the server passes it on"))
        });
        bob.hear(&items).await;
        assert_eq!(bob.shows().await, ["one"]);
        let [first, second] = match notice_first {
            false => halves,
            true => {
                let [deletion, notice] = halves;
                [notice, deletion]
            }
        };
        for _ in 0..2 {
            bob.hear(slice::from_ref(&first)).await;
            assert_eq!(bob.shows().await, ["one"], "the notice first: {notice_first}");
            assert_eq!(bob.stands().await.1, 1);
            bob = community.reopen(bob).await;
        }
        bob.hear(slice::from_ref(&second)).await;
        assert_eq!(
            bob.shows().await,
            ["recalled by Admin"],
            "the notice first: {notice_first}"
        );
        assert_eq!(bob.stands().await.1, 0);
        // There is nothing more to note about it.
        let gone = bob.messages().await;
        bob.hear(&[first, second]).await;
        assert_eq!(bob.messages().await, gone);
    }
}

/// Half of it is there when somebody vouches for who wrote the message.
#[tokio::test]
async fn what_is_known_of_a_deletion_stays_with_the_message() {
    for notice_first in [false, true] {
        let community = Community::new(true).await;
        let bob = community.member("bob").await;
        let mut keys = bob.matrix.room_keys();
        community.server.withhold_identity(&user("alice"), true);
        let alice = community.member("alice").await;
        let one = alice.says("one").await;
        bob.sync().await;
        let deletion = json!({ "redacts": one });
        let deletion = community.event("deletion", "carol", "m.room.redaction", deletion);
        let stamp = bob.shown_as(&one).await.marks().stamp;
        let notice = json!({ "v": 1, "event_id": one, "stamp": stamp, "sender": alice.me });
        let notice = community.event("notice", "carol", RECALL, notice);
        let notice = opened(notice, Some("PHONE"), Some("carol's"));
        let [first, second] = match notice_first {
            false => [&deletion, &notice],
            true => [&notice, &deletion],
        };
        bob.hear_of(&[first]).await;
        assert_eq!(bob.shows().await, ["one, UnknownDevice"]);

        community.server.withhold_identity(&user("alice"), false);
        bob.sync().await;
        bob.opens(&mut keys).await;
        assert_eq!(bob.shows().await, ["one"]);
        bob.hear_of(&[second]).await;
        assert_eq!(
            bob.shows().await,
            ["recalled by Admin"],
            "the notice first: {notice_first}"
        );
    }
}

/// Servers let through that one of their accounts deletes the message of
/// another one, whatever it may do in the channel.
#[tokio::test]
async fn a_server_gives_its_accounts_no_right_to_delete() {
    let community = Community::new(true).await;
    let bob = community.member("bob").await;
    let there = |name: &str, server: &str| UserId::new(format!("@{name}:{server}"));
    let (alice, mallory) = (there("alice", "one.test"), there("mallory", "one.test"));
    let (carol, dave, erin) = (there("carol", "two.test"), user("dave"), user("erin"));
    for (n, (author, deletes, goes)) in [
        (&alice, &mallory, false),
        (&alice, &carol, true),
        (&alice, &dave, true),
        // The server of the community can make anybody an admin.
        (&erin, &dave, true),
    ]
    .into_iter()
    .enumerate()
    {
        let event = |what: &str, sender: &UserId, event_type: &str, content: Value| RoomEvent {
            sender: sender.clone(),
            ..community.event(&format!("{what} {n}"), "", event_type, content)
        };
        let sure = |event| opened(event, Some("PHONE"), Some("somebody's"));
        let message = sure(event("message", author, "m.room.message", text("one")));
        let deletion = json!({ "redacts": message.event_id });
        let deletion = event("deletion", deletes, "m.room.redaction", deletion);
        let mut notice = empty_notice(&community.room).unwrap();
        notice["event_id"] = json!(message.event_id);
        notice["sender"] = json!(author);
        let notice = sure(event("notice", deletes, RECALL, notice));
        bob.hear_of(&[&message, &deletion, &notice]).await;
        let shown = bob.shows().await.pop();
        let expected = if goes { "recalled by Admin" } else { "one" };
        assert_eq!(shown.as_deref(), Some(expected), "{deletes} deletes that of {author}");
    }
}

/// Nobody vouches yet for the phone that it comes from, as somebody does for
/// the message.
#[tokio::test]
async fn a_notice_in_doubt_waits() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let secret = alice.matrix.generate_recovery_key().unwrap();
    let secret = RecoverySecret::Key(secret);
    alice.matrix.enable_recovery(&secret).await.unwrap();
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    let (event, stamp) = (alice.event_of(&one).await, alice.message(&one).await.marks().stamp);
    let tablet = community.phone("alice").await;
    tablet.sync().await;
    let two = tablet.says("two").await;
    bob.sync().await;
    // This one can be of the server.
    let mut made_up = empty_notice(&community.room).unwrap();
    made_up["event_id"] = json!(two);
    bob.hear_of(&[&community.event("made up", "alice", RECALL, made_up)])
        .await;
    assert_eq!(bob.shows().await, ["one", "two, UnknownDevice"]);
    tablet.sends_notice(json!({ "event_id": two })).await;
    tablet.sends_notice(json!({ "event_id": event, "stamp": stamp })).await;
    bob.sync().await;
    // It is enough for what comes from there as well.
    assert_eq!(bob.shows().await, ["one", "recalled by Sender, UnknownDevice"]);
    assert_eq!(bob.stands().await.1, 1);

    let bob = community.reopen(bob).await;
    let waiting = bob.channels.waiting().await.unwrap();
    let [(room, key)] = &waiting[..] else {
        panic!("{waiting:?}");
    };
    bob.channels.open(room, key).await.unwrap();
    assert_eq!(bob.shows().await, ["one", "recalled by Sender, UnknownDevice"]);
    tablet.matrix.recover(&secret).await.unwrap();
    // From now on the fake says who vouches for the key.
    tablet.says("three").await;
    bob.sync().await;
    bob.channels.open(room, key).await.unwrap();
    let shown = ["recalled by Sender", "recalled by Sender, UnknownDevice", "three"];
    assert_eq!(bob.shows().await, shown);
    assert_eq!(bob.stands().await.1, 1);
    assert_eq!(bob.channels.waiting().await.unwrap(), []);
}

/// The user hears nothing of it, and once its key is here it counts.
#[tokio::test]
async fn a_notice_that_cannot_be_read_does_not_show() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&bob, &carol] {
        phone.sync().await;
    }
    community.server.delay_room_keys(&community.room, &bob.me).unwrap();
    let id = MessageId::of_event(&alice.event_of(&one).await);
    carol.deletes(&id).await.unwrap();
    assert_eq!(carol.sends_out().await, []);

    let channel = async || bob.archive.conversation(&bob.conversation()).await.unwrap();
    let before = (bob.stands().await, channel().await);
    let mut changes = bob.archive.changes();
    let mut keys = bob.matrix.room_keys();
    bob.sync().await;
    assert_eq!((bob.stands().await, channel().await), before);
    // Only what the notice waits for, and beside the message who has deleted
    // it, by the word of the server.
    let news = changes.next().now_or_never().flatten().unwrap();
    let is_quiet = |change: &ArchiveChange| match change {
        ArchiveChange::RecordChanged { .. } => true,
        ArchiveChange::MessageUpdated { id: updated, .. } => *updated == id,
        _ => false,
    };
    assert!(news.iter().all(is_quiet), "{news:?}");
    let noted = bob.shown_as(&alice.event_of(&one).await).await.marks();
    assert_eq!(noted.deleted_by, slice::from_ref(&carol.me));
    assert_eq!(changes.next().now_or_never(), None);
    assert_eq!(bob.channels.waiting().await.unwrap().len(), 1);
    community.server.deliver_room_keys(&community.room, &bob.me).unwrap();
    bob.opens(&mut keys).await;
    assert_eq!(bob.shows().await, ["recalled by Admin"]);
    assert_eq!(bob.stands().await.1, 0);
    assert_eq!(bob.channels.waiting().await.unwrap(), []);
}

/// The key can come between the sync that has brought the notice and the moment
/// in which the phone gets to it.
#[tokio::test]
async fn the_key_of_a_notice_can_be_there_already() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&bob, &carol] {
        phone.sync().await;
    }
    community.server.delay_room_keys(&community.room, &bob.me).unwrap();
    let id = MessageId::of_event(&alice.event_of(&one).await);
    carol.deletes(&id).await.unwrap();
    assert_eq!(carol.sends_out().await, []);
    let items = bob.matrix.sync_once(Duration::ZERO).await.unwrap();
    community.server.deliver_room_keys(&community.room, &bob.me).unwrap();
    bob.hear(&items).await;
    assert_eq!(bob.shows().await, ["recalled by Admin"]);
    assert_eq!(bob.channels.waiting().await.unwrap(), []);
}

/// A server can leave out by what a phone without the key knows a notice. Then
/// it looks like a message until the key comes.
#[tokio::test]
async fn a_notice_that_looks_like_a_message_is_one_all_the_same() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&bob, &carol] {
        phone.sync().await;
    }
    community.server.delay_room_keys(&community.room, &bob.me).unwrap();
    let id = MessageId::of_event(&alice.event_of(&one).await);
    carol.deletes(&id).await.unwrap();
    assert_eq!(carol.sends_out().await, []);

    let mut keys = bob.matrix.room_keys();
    let mut items = bob.matrix.sync_once(Duration::ZERO).await.unwrap();
    for item in &mut items {
        if let SyncItem::Timeline(event) = item
            && event.encryption == EventEncryption::UnableToDecrypt
        {
            let relation = event.content.as_object_mut().unwrap().remove("m.relates_to");
            assert!(relation.is_some());
        }
    }
    bob.hear(&items).await;
    assert_eq!(bob.shows().await, ["one", "KeyMissing"]);
    community.server.deliver_room_keys(&community.room, &bob.me).unwrap();
    bob.opens(&mut keys).await;
    assert_eq!(bob.shows().await, ["recalled by Admin"]);
    assert_eq!(bob.stands().await.1, 0);
    assert_eq!(bob.channels.waiting().await.unwrap(), []);
}

/// A server keeps messages only so long, and the phones have them for good.
/// Somebody who may delete any message does not hear from the server that it
/// has none. Dora has never had the key.
#[tokio::test]
async fn a_message_that_the_server_has_no_more_can_be_taken_back() {
    for (encrypted, by) in [(false, "alice"), (false, "carol"), (true, "alice"), (true, "carol")] {
        let community = Community::with_admins(encrypted, &["carol"]).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let carol = community.member("carol").await;
        let mut old = community.text("old", "alice");
        if encrypted {
            old.content = numbered("old", 1);
            old = opened(old, Some("phone"), Some("alice"));
        }
        for phone in [&alice, &bob, &carol] {
            phone.hear_of(&[&old]).await;
            assert_eq!(phone.shows().await, ["old"]);
        }
        let dora = community.member("dora").await;
        let unread = RoomEvent {
            event_type: "m.room.encrypted".to_owned(),
            content: json!({ "session_id": "key" }),
            encryption: EventEncryption::UnableToDecrypt,
            ..old.clone()
        };
        dora.hear_of(&[if encrypted { &unread } else { &old }]).await;
        assert_eq!(dora.shows().await, [if encrypted { "KeyMissing" } else { "old" }]);
        let id = MessageId::of_event(&old.event_id);
        let who = if by == "alice" { &alice } else { &carol };
        who.deletes(&id).await.unwrap();
        assert_eq!(who.sends_out().await, []);
        assert_eq!(who.still_to_do().await, NOTHING);
        let expected = if by == "alice" {
            "recalled by Sender"
        } else {
            "recalled by Admin"
        };
        for phone in [&alice, &bob, &carol, &dora] {
            phone.sync().await;
            assert_eq!(phone.shows().await, [expected], "{encrypted}");
        }
    }
}

/// It is another device then, which the server does not tell what became of
/// the messages of the one before.
#[tokio::test]
async fn what_was_taken_back_goes_on_after_a_new_login() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let secret = RecoverySecret::Key(alice.matrix.generate_recovery_key().unwrap());
        alice.matrix.enable_recovery(&secret).await.unwrap();
        alice.matrix.reset_key_backup(&secret).await.unwrap();
        alice.writes("zero").await;
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        alice.sync().await;
        let two = alice.writes("two").await;
        community.server.lose_answers_to_messages(true);
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        // The room keys get into the key backup.
        alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        bob.sync().await;
        assert_eq!(bob.shows().await, ["zero", "one", "two"]);
        for id in [&one, &two] {
            alice.takes_back(id).await.unwrap();
        }
        assert_eq!(alice.still_to_do().await, ["back", "out", "was"]);

        let alice = community.log_in_again(alice).await;
        alice.matrix.recover(&secret).await.unwrap();
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, ["out"], "nobody knows what became of it");
        assert_eq!(community.has(&bob).await, ["zero", "two"]);
        let shown = ["zero", "…", "recalled by Sender", "recalled by Sender"];
        let mut now = alice.shows().await;
        now.sort_by_key(|what| (what != "zero", what != "…"));
        assert_eq!(now, shown);

        // It turns up in what is missing.
        alice.matrix.restore_room_keys_from_backup().await.unwrap();
        let gap = alice.gap_after("zero").await;
        alice.channels.fill_gap(&community.room, &gap).await.unwrap();
        assert_eq!(alice.still_to_do().await, ["back", "was"]);
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        assert_eq!(community.has(&bob).await, ["zero"]);
        for phone in [&alice, &bob] {
            phone.sync().await;
            assert_eq!(
                phone.shows().await,
                ["zero", "recalled by Sender", "recalled by Sender"]
            );
        }
    }
}

/// It may still take back what it said itself. In an encrypted channel the
/// others hear of it as soon as the account can say something again.
#[tokio::test]
async fn a_suspended_account_takes_back_only_its_own() {
    for encrypted in [false, true] {
        let community = Community::with_admins(encrypted, &["carol"]).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let carol = community.member("carol").await;
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        let one = MessageId::of_event(&alice.event_of(&one).await);
        let two = carol.writes("two").await;
        assert_eq!(carol.sends_out().await, []);
        for phone in [&bob, &carol] {
            phone.sync().await;
        }
        community.server.set_suspended(&carol.me, true);
        let carol = community.reopen_as(carol, true).await;
        carol.sync().await;
        // The phone knows that without the server.
        community.network.set_reachable(false);
        assert_eq!(carol.deletes(&one).await, Err(UsirError::suspended()));
        community.network.set_reachable(true);
        carol.deletes(&two).await.unwrap();
        assert_eq!(carol.sends_out().await, []);
        let to_do: &[&str] = if encrypted { &["back"] } else { &[] };
        assert_eq!(carol.still_to_do().await, to_do);
        assert_eq!(community.has(&bob).await, ["one"]);
        bob.sync().await;
        let there = if encrypted { "two" } else { "recalled by Sender" };
        assert_eq!(bob.shows().await, ["one", there]);

        community.server.set_suspended(&carol.me, false);
        let carol = community.reopen(carol).await;
        for phone in [&carol, &bob] {
            phone.sync().await;
            assert_eq!(carol.sends_out().await, []);
            assert_eq!(phone.shows().await, ["one", "recalled by Sender"]);
        }
        assert_eq!(carol.still_to_do().await, NOTHING);
    }
}

/// Right after the server has deleted it, and before the others hear of that,
/// somebody silences everybody or puts the user out. Whoever puts the phone
/// away at once leaves them time for that.
#[tokio::test]
async fn the_others_hear_of_it_once_the_user_may_speak_again() {
    let outside = UsirError::new(ErrorKind::Conflict, OUTSIDE_COMMUNITY, "not in the space");
    // Without an error the user is put out.
    let refusals = [Some(forbidden()), Some(outside), None];
    for (refusal, is_restarted) in refusals.iter().flat_map(|refusal| [(refusal, false), (refusal, true)]) {
        let case = format!("{refusal:?}, {is_restarted}");
        let community = Community::with_admins(true, &["carol"]).await;
        let (mut alice, bob) = (community.member("alice").await, community.member("bob").await);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        for phone in [&alice, &bob] {
            phone.sync().await;
        }
        alice.takes_back(&one).await.unwrap();
        alice.has_it_deleted().await;
        match refusal {
            Some(refusal) => community.server.refuse_messages(Some(refusal.clone())),
            None => community.service.kick(&community.room, &alice.me, None).await.unwrap(),
        }
        // The phone asks once, and not again for everything that happens.
        for _ in 0..3 {
            assert_eq!(alice.sends_out().await, [], "{case}");
            assert_eq!(alice.refusals(), 1, "{case}");
            assert_eq!(alice.still_to_do().await, ["back"], "{case}");
            assert_eq!(alice.shows().await[0], "recalled by Sender", "{case}");
            if refusal.is_some() {
                alice.hear_of(&[&community.text("two", "carol")]).await;
            }
            alice.sync().await;
        }
        if is_restarted {
            alice = community.reopen(alice).await;
            alice.sync().await;
        }
        let sending = alice.channels.keep_sending(|| (), |(), _, _| pending());
        let mut sending = Box::pin(sending);
        assert_eq!(goes_on(&mut sending, 500).await, None, "{case}");
        assert_eq!(alice.refusals(), 1 + usize::from(is_restarted), "{case}");
        assert_eq!(alice.still_to_do().await, ["back"], "{case}");
        bob.sync().await;
        assert_eq!(bob.shows().await[0], "one", "{case}");

        match refusal {
            Some(_) => {
                community.server.refuse_messages(None);
                community.has_admins(&["carol", "dave"]).await;
            }
            None => community.server.force_join(&community.room, &alice.me).unwrap(),
        }
        alice.sync().await;
        assert_eq!(goes_on(&mut sending, 500).await, None, "{case}");
        assert_eq!(alice.still_to_do().await, NOTHING, "{case}");
        assert_eq!(community.notices(&bob).len(), 1, "{case}");
        for phone in [&alice, &bob] {
            phone.sync().await;
            assert_eq!(phone.shows().await[0], "recalled by Sender", "{case}");
        }
    }
}

/// A sync says that before the phone has the answer from when they were not.
#[tokio::test]
async fn the_user_may_speak_again_before_the_phone_hears_of_the_refusal() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&alice, &bob] {
        phone.sync().await;
    }
    alice.takes_back(&one).await.unwrap();
    alice.has_it_deleted().await;
    community.server.refuse_messages(Some(forbidden()));
    community.server.hold_answers_to_messages(true);
    let mut tries = Tries::default();
    let mut asking = Box::pin(alice.channels.inner.recall_next(&alice.room, &mut tries));
    assert!(goes_on(&mut asking, 50).await.is_none());
    community.server.refuse_messages(None);
    community.has_admins(&["carol", "dave"]).await;
    alice.sync().await;
    community.server.hold_answers_to_messages(false);
    asking.await.unwrap();
    assert_eq!(alice.refusals(), 1);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.still_to_do().await, NOTHING);
    bob.sync().await;
    assert_eq!(bob.shows().await, ["recalled by Sender"]);
}

/// What the phone hears of that need not say anything about the rights.
#[tokio::test]
async fn whoever_was_out_for_a_moment_tells_the_others_after_that() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&alice, &bob] {
        phone.sync().await;
    }
    alice.takes_back(&one).await.unwrap();
    alice.has_it_deleted().await;
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.still_to_do().await, ["back"]);

    community.server.refuse_messages(None);
    let left = community.alice_moves("left", "join", "leave");
    let is_back = community.alice_moves("is back", "leave", "join");
    alice.hear_of(&[&left, &is_back]).await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.still_to_do().await, NOTHING);
    bob.sync().await;
    assert_eq!(bob.shows().await[0], "recalled by Sender");
}

/// Nothing that happens in the channel would change what the server says.
#[tokio::test]
async fn a_notice_that_no_server_takes_does_not_stay() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    alice.takes_back(&one).await.unwrap();
    alice.has_it_deleted().await;
    community
        .server
        .refuse_messages(Some(UsirError::invalid_input("no such thing")));
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.still_to_do().await, NOTHING);
    assert_eq!(alice.shows().await, ["recalled by Sender"]);
}

/// The phone that comes in its place goes on with it.
#[tokio::test]
async fn what_is_still_to_do_is_in_a_backup() {
    for (encrypted, is_deleted) in [(false, false), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let secret = RecoverySecret::Key(alice.matrix.generate_recovery_key().unwrap());
        alice.matrix.enable_recovery(&secret).await.unwrap();
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        for phone in [&alice, &bob] {
            phone.sync().await;
        }
        alice.takes_back(&one).await.unwrap();
        if is_deleted {
            let event = alice.event_of(&one).await;
            alice.matrix.redact(&community.room, &event).await.unwrap();
            alice.sync().await;
        }
        let rows = alice.archive.export(None, 1000).await.unwrap();
        drop(alice);

        let archive = Arc::new(MemoryArchive::new());
        archive.import(rows).await.unwrap();
        let matrix = community.server.logged_in_client("alice").await;
        matrix.recover(&secret).await.unwrap();
        let alice = community.app(matrix, archive, Arc::default(), false);
        assert_eq!(alice.still_to_do().await, ["back"]);
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        assert_eq!(community.has(&bob).await, NOTHING);
        for phone in [&alice, &bob] {
            phone.sync().await;
            let mut shown = phone.shows().await;
            shown.retain(|what| what != "…");
            assert_eq!(shown, ["recalled by Sender"]);
        }
    }
}

/// The phone that takes the backup in can have that message already, by the ID
/// of its event. It hears of it like the others.
#[tokio::test]
async fn a_backup_takes_back_what_is_here_already() {
    let how_far = [
        (false, false, false),
        (true, true, false),
        (true, false, false),
        (true, false, true),
    ];
    for (encrypted, is_unsure, is_deleted) in how_far {
        let community = Community::new(encrypted).await;
        let (old, bob) = (community.member("alice").await, community.member("bob").await);
        let secret = RecoverySecret::Key(old.matrix.generate_recovery_key().unwrap());
        old.matrix.enable_recovery(&secret).await.unwrap();
        let alice = community.phone("alice").await;
        alice.matrix.recover(&secret).await.unwrap();
        alice.sync().await;
        community.server.lose_answers_to_messages(is_unsure);
        let one = old.writes("one").await;
        assert_eq!(old.sends_out().await.len(), usize::from(is_unsure));
        community.server.lose_answers_to_messages(false);
        assert_eq!(old.sends_out().await, []);
        for phone in [&alice, &bob] {
            phone.sync().await;
        }
        old.takes_back(&one).await.unwrap();
        if is_deleted {
            old.sync().await;
            let event = old.event_of(&one).await;
            old.matrix.redact(&community.room, &event).await.unwrap();
            old.sync().await;
        }
        let rows = old.archive.export(None, 1000).await.unwrap();
        drop(old);

        alice.archive.import(rows).await.unwrap();
        let alice = community.reopen(alice).await;
        assert_eq!(alice.still_to_do().await, ["back"]);
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        assert_eq!(community.has(&bob).await, NOTHING);
        for phone in [&alice, &bob] {
            phone.sync().await;
            let mut shown = phone.shows().await;
            shown.retain(|what| what != "…");
            assert_eq!(shown, ["recalled by Sender"], "{is_unsure}, {is_deleted}");
        }
    }
}

/// The user sees that everybody still has it, and can try once more.
#[tokio::test]
async fn a_message_that_the_server_does_not_delete_stands_again() {
    for (encrypted, is_placed) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let one = alice.writes("one").await;
        alice.writes("two").await;
        assert_eq!(alice.sends_out().await, []);
        if is_placed {
            alice.sync().await;
        }
        let before = alice.message(&one).await;
        for _ in 0..2 {
            alice.takes_back(&one).await.unwrap();
        }
        community.server.refuse_messages(Some(forbidden()));
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.message(&one).await, before);
        let state = alice.channels.state_of(&community.room, &before);
        assert_eq!(state, Some(OutgoingState::NotRecalled(forbidden())));

        let alice = community.reopen(alice).await;
        for _ in 0..2 {
            assert_eq!(alice.sends_out().await, []);
            assert_eq!(alice.still_to_do().await, ["back"]);
            assert_eq!(alice.shows().await, ["one (not recalled)", "two"]);
            alice.sync().await;
        }
        assert!(!alice.message(&one).await.marks().unplaced);
        bob.sync().await;
        community.server.refuse_messages(None);
        alice.takes_back(&one).await.unwrap();
        assert_eq!(alice.shows().await, ["recalled by Sender", "two"]);
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        for phone in [&alice, &bob] {
            phone.sync().await;
            assert_eq!(phone.shows().await, ["recalled by Sender", "two"]);
        }
    }
}

/// The server refuses it to the user, who may not say anything any more. An
/// admin does the same before or after that.
#[tokio::test]
async fn what_somebody_else_has_deleted_does_not_stand_again() {
    for (encrypted, is_first) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::with_admins(encrypted, &["carol"]).await;
        let (alice, carol) = (community.member("alice").await, community.member("carol").await);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        for phone in [&alice, &carol] {
            phone.sync().await;
        }
        alice.takes_back(&one).await.unwrap();
        let refused = async || {
            community.server.refuse_messages(Some(forbidden()));
            assert_eq!(alice.sends_out().await, []);
            community.server.refuse_messages(None);
        };
        if !is_first {
            refused().await;
            assert_eq!(alice.shows().await, ["one (not recalled)"]);
        }
        let event = alice.event_of(&one).await;
        carol.deletes(&MessageId::of_event(&event)).await.unwrap();
        if !is_first {
            // In an encrypted channel that alone says that she has.
            assert_eq!(carol.sends_out().await, []);
        }
        alice.sync().await;
        // The others are to hear it from her as well, as soon as she may say it.
        let to_do: &[&str] = if encrypted && is_first { &["back"] } else { &[] };
        for _ in 0..2 {
            assert_eq!(alice.still_to_do().await, to_do, "{encrypted}, {is_first}");
            refused().await;
        }
        // Her notice changes nothing when it was the user who did it first.
        assert_eq!(carol.sends_out().await, []);
        alice.sync().await;
        let by = if is_first {
            "recalled by Sender"
        } else {
            "recalled by Admin"
        };
        assert_eq!(alice.shows().await, [by]);
    }
}

/// What the phone has heard meanwhile about where the message is, and with
/// which key it was encrypted, stays.
#[tokio::test]
async fn a_message_stands_again_where_it_is() {
    for is_confirmed in [true, false] {
        let community = Community::new(true).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        bob.says("zero").await;
        community.server.lose_answers_to_messages(!is_confirmed);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await.len(), usize::from(!is_confirmed));
        community.server.lose_answers_to_messages(false);
        assert_eq!(alice.sends_out().await, []);
        alice.takes_back(&one).await.unwrap();

        // The clock of another server is ahead.
        let mut items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        for item in &mut items {
            if let SyncItem::Timeline(event) = item
                && event.sender == bob.me
            {
                event.origin_server_ts = event.origin_server_ts + HOUR;
            }
        }
        alice.hear(&items).await;
        let gone = alice.message(&one).await;
        assert!(!gone.marks().unplaced && gone.marks().sent_at.is_some());
        community.server.refuse_messages(Some(forbidden()));
        assert_eq!(alice.sends_out().await, []);
        bob.sync().await;
        let there = bob.shown_as(gone.event_id.as_ref().unwrap()).await;
        let stands = alice.message(&one).await;
        assert_eq!(alice.shows().await, ["zero", "one (not recalled)"]);
        assert_eq!(stands.timestamp, gone.timestamp);
        let marks = Marks {
            stamp: there.marks().stamp,
            ..gone.marks()
        };
        assert!(marks.stamp.is_some());
        assert_eq!(stands.marks(), marks, "{is_confirmed}");
    }
}

/// While the server refuses it to the user, a sync brings that somebody else
/// has deleted the message there. In an encrypted channel the others hear of
/// that from nobody but this phone.
#[tokio::test]
async fn a_refusal_can_come_too_late() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&alice, &bob] {
        phone.sync().await;
    }
    alice.takes_back(&one).await.unwrap();
    let event = alice.event_of(&one).await;
    community.server.refuse_messages(Some(forbidden()));
    community.server.hold_answers_to_messages(true);
    let mut tries = Tries::default();
    let mut asking = Box::pin(alice.channels.inner.recall_next(&alice.room, &mut tries));
    assert!(goes_on(&mut asking, 50).await.is_none());
    community.server.refuse_messages(None);

    // Another app of hers, which sends no notice.
    let deleted = carol.matrix.redact(&community.room, &event).now_or_never();
    assert!(deleted.is_none(), "its answer waits as well");
    alice.sync().await;
    community.server.hold_answers_to_messages(false);
    asking.await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.still_to_do().await, NOTHING);
    for phone in [&alice, &bob] {
        phone.sync().await;
        assert_eq!(phone.shows().await, ["recalled by Sender"]);
    }
}

/// The user has left it, so a new login does not know the channel at all. What
/// was to go from there is still there for the others.
#[tokio::test]
async fn whoever_is_out_of_the_channel_takes_nothing_back() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        // At this one the phone looks first.
        community.server.lose_answers_to_messages(true);
        let two = alice.writes("two").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        assert_eq!(alice.sends_out().await, []);
        for id in [&one, &two] {
            alice.takes_back(id).await.unwrap();
        }
        alice.matrix.leave(&community.room).await.unwrap();

        let alice = community.log_in_again(alice).await;
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.shows().await, ["one (not recalled)", "two (not recalled)"]);
        assert_eq!(community.has(&bob).await, ["one", "two"]);
    }
}

/// The user has done that on another phone, or somebody else has.
#[tokio::test]
async fn nobody_hears_twice_of_what_is_gone_already() {
    for (encrypted, is_known) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        community.server.lose_answers_to_messages(!is_known);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await.len(), usize::from(!is_known));
        community.server.lose_answers_to_messages(false);
        assert_eq!(alice.sends_out().await, []);
        let event = alice.event_of(&one).await;
        community.service.redact(&community.room, &event).await.unwrap();

        alice.takes_back(&one).await.unwrap();
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        // When nobody knows which one it was, there is nothing to say.
        let notices = community.notices(&bob).len();
        assert_eq!(notices, usize::from(encrypted && is_known), "{encrypted}, {is_known}");
        alice.sync().await;
        assert_eq!(alice.shows().await, ["recalled by Sender"]);
    }
}

/// The phone of the admin cannot read it before. The others can, and hear
/// which one it is.
#[tokio::test]
async fn the_key_of_a_message_can_come_while_the_server_deletes_it() {
    let community = Community::with_admins(true, &["carol"]).await;
    let (bob, carol) = (community.member("bob").await, community.member("carol").await);
    community.server.delay_room_keys(&community.room, &carol.me).unwrap();
    let alice = community.member("alice").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for phone in [&bob, &carol] {
        phone.sync().await;
    }
    assert_eq!(bob.shows().await, ["one"]);
    assert_eq!(carol.shows().await, ["KeyMissing"]);

    let mut keys = carol.matrix.room_keys();
    let id = MessageId::of_event(&alice.event_of(&one).await);
    community.server.hold_answers_to_messages(true);
    let mut deleting = Box::pin(carol.deletes(&id));
    assert!(goes_on(&mut deleting, 50).await.is_none());
    community.server.deliver_room_keys(&community.room, &carol.me).unwrap();
    carol.opens(&mut keys).await;
    assert_eq!(carol.shows().await, ["one"]);
    community.server.hold_answers_to_messages(false);
    deleting.await.unwrap();
    assert_eq!(carol.sends_out().await, []);
    for phone in [&bob, &carol] {
        phone.sync().await;
        assert_eq!(phone.shows().await, ["recalled by Admin"]);
    }
}

/// From then on the server alone deletes nothing that the phones can read.
#[tokio::test]
async fn a_channel_that_was_encrypted_later_needs_notices() {
    let community = Community::with_admins(false, &["carol"]).await;
    let mut phones = Vec::new();
    for name in ["alice", "bob", "carol"] {
        phones.push(community.member(name).await);
    }
    let encryption = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let encryption = StateEvent::new("m.room.encryption", encryption);
    community.service.send_state(&community.room, encryption).await.unwrap();
    for phone in &mut phones {
        phone.rule = KeyRule::Community {
            space: community.space.clone(),
        };
        phone.sync().await;
    }
    let [alice, bob, carol] = &phones[..] else {
        unreachable!("three members");
    };
    let mut written = Vec::new();
    for body in ["one", "two"] {
        written.push(alice.writes(body).await);
    }
    assert_eq!(alice.sends_out().await, []);
    for phone in &phones {
        phone.sync().await;
        assert_eq!(phone.shows().await, ["Encrypted", "one", "two"]);
    }
    alice.takes_back(&written[0]).await.unwrap();
    let two = MessageId::of_event(&alice.event_of(&written[1]).await);
    carol.deletes(&two).await.unwrap();
    for phone in [alice, carol] {
        assert_eq!(phone.sends_out().await, []);
    }
    for phone in [alice, bob, carol] {
        phone.sync().await;
        let left = ["Encrypted", "recalled by Sender", "recalled by Admin"];
        assert_eq!(phone.shows().await, left);
    }
}

#[tokio::test]
async fn what_is_no_message_cannot_be_deleted() {
    let community = Community::with_admins(true, &["alice"]).await;
    let alice = community.member("alice").await;
    alice.says("one").await;
    // A new phone does not have everything.
    let alice = community.phone("alice").await;
    alice.sync().await;
    let gap = alice.messages().await.swap_remove(0);
    assert!(gap.marks().gap.is_some());
    let line = MessageRecord::of_note(
        alice.conversation(),
        MessageId::new("note/one"),
        alice.me.clone(),
        community.clock.now(),
        TimelineNote::Encrypted,
    );
    let line_id = line.id.clone();
    alice.archive.commit(vec![Mutation::InsertMessage(line)]).await.unwrap();
    let before = alice.messages().await;
    for id in [gap.id, line_id, MessageId::new("$nothing")] {
        let refused = alice.deletes(&id).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound, "{id}");
    }
    assert_eq!(alice.messages().await, before);
    // Nobody but this phone has the user's own.
    let two = alice.writes("two").await;
    alice.deletes(&two).await.unwrap();
    assert_eq!(alice.messages().await, before);
    assert_eq!(alice.still_to_do().await, NOTHING);
}

/// Without encryption the phone shows it as another message of the user, as
/// long as the server does not say that it is this one.
#[tokio::test]
async fn an_answer_can_name_what_was_taken_back_meanwhile() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.server.lose_answers_to_messages(true);
    alice.writes("one").await;
    assert_eq!(alice.sends_out().await.len(), 1);
    let mut items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    let mut events = Vec::new();
    for item in &mut items {
        if let SyncItem::Timeline(event) = item
            && event.sent_as.take().is_some()
        {
            events.push(event.event_id.clone());
        }
    }
    alice.hear(&items).await;
    assert_eq!(alice.shows().await, ["one", "one (waiting)"]);
    let other = MessageId::of_event(&events[0]);
    alice.takes_back(&other).await.unwrap();
    assert_eq!(alice.shows().await, ["recalled by Sender", "one (waiting)"]);

    community.server.lose_answers_to_messages(false);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.still_to_do().await, NOTHING);
    assert_eq!(community.has(&bob).await, NOTHING);
    for _ in 0..2 {
        assert_eq!(alice.shows().await, ["recalled by Sender"]);
        alice.sync().await;
    }
}

/// A backup can bring the message as the event that it is, while this phone
/// has not heard yet which one that is. One of whose origin nobody knows can
/// say anything of it.
#[tokio::test]
async fn an_answer_can_name_what_a_backup_has_brought() {
    for is_old in [false, true] {
        let community = Community::new(true).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        community.server.lose_answers_to_messages(true);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        bob.sync().await;
        let event = bob.messages().await.pop().unwrap().event_id.unwrap();
        community.service.redact(&community.room, &event).await.unwrap();
        bob.sync().await;
        assert_eq!(bob.shows().await, ["one, deleted"]);

        let mut brought = bob.shown_as(&event).await;
        let mut noted = brought.marks();
        noted.note_deletion(&user("carol"));
        noted.note_claim(&user("dave"));
        assert!(brought.set_marks(&noted));
        if is_old {
            brought.content["body"] = json!("something else");
            assert!(brought.mark_from_old_backup());
        }
        let changes = vec![Mutation::PutMessage(brought)];
        alice.archive.commit(changes).await.unwrap();
        assert_eq!(alice.shows().await.len(), 2);
        assert_eq!(alice.sends_out().await, []);
        let is_known = !is_old;
        let now = if is_known { "one, deleted" } else { "one" };
        assert_eq!(alice.shows().await, [now]);
        let marks = alice.message(&one).await.marks();
        let expected = match is_known {
            true => noted,
            false => Marks {
                unplaced: true,
                ..Marks::default()
            },
        };
        assert_eq!(marks, expected);
        alice.sync().await;
        assert_eq!(alice.shows().await, ["one, deleted"]);
    }
}

/// They go from the phone at once, and from the server with the message, or a
/// day after that never got there.
#[tokio::test]
async fn the_files_of_a_message_go_with_it() {
    for (encrypted, is_known) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        community.server.lose_answers_to_messages(!is_known);
        let id = alice.sends_file("plan.pdf", 1000).await;
        assert_eq!(alice.sends_out().await.len(), usize::from(!is_known));
        community.server.lose_answers_to_messages(false);
        assert_eq!(community.has(&bob).await, ["plan.pdf"]);
        let there = file_of(&alice.message(&id).await.content).unwrap().uri;
        assert!(community.server.file_at(&there).is_some());

        alice.takes_back(&id).await.unwrap();
        let chat = alice.conversation();
        let ids = [id];
        assert_eq!(alice.archive.files_of(&chat, &ids).await.unwrap(), []);
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.still_to_do().await, NOTHING);
        assert_eq!(community.has(&bob).await, NOTHING);
        for _ in 0..2 {
            alice.media.settle_all().await.unwrap();
        }
        if is_known {
            assert_eq!(community.used(&alice).await, 0, "the server knows whose file it was");
        }
        community.clock.advance(DAY * 3);
        assert!(community.server.file_at(&there).is_none(), "{encrypted}, {is_known}");
        assert_eq!(alice.archive.noted_files("media").await.unwrap(), []);
    }
}

/// The phone brings them back from the server.
#[tokio::test]
async fn a_message_stands_again_with_its_files() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let id = alice.sends_file("plan.pdf", 1000).await;
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    alice.takes_back(&id).await.unwrap();
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf (not recalled)"]);
    assert_eq!(alice.opens_file(&id).await, bytes(1000));
    assert!(alice.has_its_files_kept(&community, &id).await);
}
