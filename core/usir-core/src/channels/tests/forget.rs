// SPDX-License-Identifier: AGPL-3.0-only

//! The user deletes a community that the account is out of from the phone.

use std::future::pending;
use std::pin::pin;

use tokio::sync::oneshot;

use super::kept::Here;
use super::outgoing::Number;
use super::queue::{Back, Out};
use super::sending::goes_on;
use super::*;

impl Community {
    /// The user of `phone` deletes it there.
    pub(super) async fn is_deleted_from(&self, phone: &Phone) -> Result<()> {
        let delete = async |changes: Vec<Mutation>| {
            let changes = [changes, vec![self.record(None)]].concat();
            phone.archive.commit(changes).await.map(drop)
        };
        phone.channels.forget(&self.space, delete).await
    }

    /// `name` leaves the channel, as a sync tells that.
    fn left(&self, name: &str) -> RoomEvent {
        let content = json!({ "membership": "leave" });
        RoomEvent {
            state_key: Some(user(name).to_string()),
            ..self.event(&format!("{name} left"), name, "m.room.member", content)
        }
    }
}

impl Phone {
    /// What there is in the archive: the rooms of the conversations, and what
    /// is kept about channels.
    async fn has(&self) -> (Vec<RoomId>, Vec<String>) {
        let conversations = self.archive.conversations().await.unwrap();
        let rooms = conversations.into_iter().filter_map(|kept| kept.room_id).collect();
        let records = self.archive.records("channel", "").await.unwrap();
        (rooms, records.into_iter().map(|(key, _)| key).collect())
    }

    async fn has_nothing(&self) -> bool {
        self.has().await == (Vec::new(), vec!["device".to_owned()])
    }
}

#[tokio::test]
async fn nothing_of_its_channels_stays() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.server.delay_room_keys(&community.room, &alice.me).unwrap();
    for body in ["one", "two"] {
        bob.says(body).await;
    }
    alice.sync().await;
    assert_eq!(alice.stands().await.1, 2);
    let key = &alice.channels.waiting().await.unwrap()[0].1;
    let prefix = format!("waits/{}/{key}/", community.room);
    let (rooms, records) = alice.has().await;
    assert_eq!(rooms, std::slice::from_ref(&community.room));
    let waiting = records.iter().filter(|record| record.starts_with(&prefix));
    assert_eq!((records.len(), waiting.count()), (4, 2));
    assert!(records.contains(&format!("here/{}", community.room)));

    // Another channel of it, one of another community, and a direct chat.
    let now = community.clock.now();
    let [other, elsewhere, direct] = ["other", "elsewhere", "direct"].map(|room| RoomId::new(format!("!{room}")));
    let another = RoomId::new("!another");
    let conversation = |room: &RoomId, space: &RoomId| {
        let space = Some(space.clone());
        let about = About {
            space,
            ..About::default()
        };
        about.into_record(room, now).unwrap()
    };
    let chat = ConversationRecord {
        id: ConversationId::new("chat"),
        kind: ConversationKind::Direct,
        ..conversation(&direct, &community.space)
    };
    let here = Here {
        device: DeviceId::new("ALICE"),
        since: now,
        latest: Vec::new(),
    };
    let waits = Waiting {
        room: elsewhere.clone(),
        key: key.clone(),
        message: MessageId::new("$one"),
        notice: None,
    };
    let goes = |room: &RoomId| Out {
        room: room.clone(),
        message: MessageId::new("mine"),
        device: here.device.clone(),
        tried: None,
        failed: None,
        file: None,
        taken_back: None,
        deleted: Vec::new(),
    };
    let goes = |room: &RoomId| kept::changes(&[], &[goes(room)]).unwrap().remove(0);
    let taken_back = |room: &RoomId| Back {
        room: room.clone(),
        message: MessageId::new("gone"),
        event: EventId::new("$gone"),
        says: None,
        stamp: None,
        sender: None,
        is_deleted: false,
        failed: None,
    };
    let taken_back = |room: &RoomId| kept::changes(&[], &[taken_back(room)]).unwrap().remove(0);
    let was = |room: &RoomId| kept::write(format!("was/{room}/gone"), Some(&text("gone"))).unwrap();
    let more = vec![
        Mutation::PutConversation(conversation(&other, &community.space)),
        here.write(&other).unwrap(),
        goes(&other),
        taken_back(&other),
        was(&other),
        kept::write(Number::key(&other), Some(&1)).unwrap(),
        Mutation::PutConversation(conversation(&elsewhere, &another)),
        here.write(&elsewhere).unwrap(),
        waits.begins().unwrap(),
        goes(&elsewhere),
        taken_back(&elsewhere),
        was(&elsewhere),
        kept::write(Number::key(&elsewhere), Some(&1)).unwrap(),
        Mutation::PutConversation(chat),
    ];
    alice.archive.commit(more).await.unwrap();
    community.is_deleted_from(&alice).await.unwrap();
    let (mut rooms, records) = alice.has().await;
    rooms.sort();
    assert_eq!(rooms, [direct, elsewhere.clone()]);
    let kept = [
        format!("back/{elsewhere}/gone"),
        "device".to_owned(),
        format!("here/{elsewhere}"),
        format!("number/{elsewhere}"),
        format!("out/{elsewhere}/mine"),
        format!("waits/{elsewhere}/{key}/$one"),
        format!("was/{elsewhere}/gone"),
    ];
    assert_eq!(records, kept);
    assert_eq!(alice.stands().await, stand(&[], 0, None));
    assert_eq!(alice.channels.waiting().await.unwrap().len(), 1);
}

#[tokio::test]
async fn they_go_with_the_community_or_stay() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    let before = (alice.has().await, alice.stands().await);
    alice.archive.fail_next_commit();
    community.is_deleted_from(&alice).await.unwrap_err();
    assert_eq!((alice.has().await, alice.stands().await), before);

    bob.says("two").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "one", "two"], 2, None));
    community.is_deleted_from(&alice).await.unwrap();
    assert!(alice.has_nothing().await);
}

/// Neither do the messages of the user go out any more. One that is under way
/// goes, but does not come back to the phone with the answer.
#[tokio::test]
async fn what_is_on_its_way_goes_with_them() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.server.hold_answers_to_messages(true);
    let mut sending = Box::pin(alice.channels.keep_sending(|| (), |(), _, _| pending()));
    for body in ["one", "two"] {
        alice.writes(body).await;
        assert_eq!(goes_on(&mut sending, 10).await, None);
    }
    let mut outgoing = alice.channels.outgoing(&community.room);
    assert_eq!(outgoing.next().await.unwrap().len(), 2);
    community.is_deleted_from(&alice).await.unwrap();
    assert!(alice.has_nothing().await);
    assert_eq!(outgoing.next().now_or_never(), Some(Some(Vec::new())));

    community.server.hold_answers_to_messages(false);
    assert_eq!(goes_on(&mut sending, 100).await, None);
    assert!(alice.has_nothing().await);
    assert_eq!(community.has(&bob).await, ["one"]);
}

/// The syncs can bring something of a channel for as long as the account is
/// in there for its server, and the end of that in any case.
#[tokio::test]
async fn what_comes_late_goes_with_the_last_of_it() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    bob.says("two").await;
    alice.matrix.leave(&community.room).await.unwrap();
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    community.is_deleted_from(&alice).await.unwrap();
    let mut changes = alice.archive.changes();
    for _ in 0..2 {
        alice.hear(&items).await;
        assert!(alice.has_nothing().await);
    }
    // Nor was there anything in between.
    assert_eq!(changes.next().now_or_never(), None);

    let gone = SyncItem::Gone {
        room_id: community.room.clone(),
    };
    for last in [SyncItem::Timeline(community.left("alice")), gone] {
        let late = [community.text("three", "bob"), community.left("bob")];
        alice.hear_of(&late.each_ref()).await;
        alice.writes("from a page that was still open").await;
        assert_eq!(alice.has().await.0, std::slice::from_ref(&community.room));
        // Nobody asks for it, and nothing is lost when the disk is full.
        alice.archive.fail_next_commit();
        let news = [last];
        let news = &News::of(&news)[0];
        alice.channels.take(news, false).await.unwrap_err();
        alice.channels.take(news, false).await.unwrap();
        assert!(alice.has_nothing().await);
        let on_their_way = alice.channels.outgoing(&community.room).next().await;
        assert_eq!(on_their_way, Some(Vec::new()));
    }
}

#[tokio::test]
async fn whatever_comes_meanwhile_waits() {
    let community = Community::new(false).await;
    let alice = community.member("alice").await;
    let one = SyncItem::Timeline(community.text("one", "bob"));
    let gone = SyncItem::Gone {
        room_id: community.room.clone(),
    };
    for (item, begins_anew) in [(one, true), (gone, false)] {
        let (go, went) = oneshot::channel();
        let delete = async |changes: Vec<Mutation>| {
            assert_eq!(went.await, Ok(()));
            alice.archive.commit(changes).await.map(drop)
        };
        let mut deleted = pin!(alice.channels.forget(&community.space, delete));
        assert!(deleted.as_mut().now_or_never().is_none());
        let items = [item];
        let mut heard = pin!(alice.hear(&items));
        assert!(heard.as_mut().now_or_never().is_none());
        go.send(()).unwrap();
        deleted.await.unwrap();
        assert!(alice.has_nothing().await);
        heard.await;
        assert_eq!(!alice.has_nothing().await, begins_anew);
    }
}

/// What was there before that is not new to them, unlike for somebody who
/// only comes back.
#[tokio::test]
async fn whoever_joins_again_after_that_begins_anew() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    alice.matrix.leave(&community.room).await.unwrap();
    alice.sync().await;
    community.is_deleted_from(&alice).await.unwrap();

    bob.says("two").await;
    community.let_in("alice");
    alice.archive.commit(vec![community.record(Some("{}"))]).await.unwrap();
    bob.says("three").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "three"], 1, None));
    alice.channels.fetch_older(&community.room).await.unwrap();
    let all = stand(&["one", "two", "three"], 1, Some(Start::Beginning));
    assert_eq!(alice.stands().await, all);
}
