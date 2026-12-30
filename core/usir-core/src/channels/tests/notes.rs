// SPDX-License-Identifier: AGPL-3.0-only

//! The lines between the messages.

use std::ops::Range;

use usir_community::ByOperator;
use usir_types::archive::MemberChange;
use usir_types::matrix::{ReplacedState, TimelineGap};

use super::*;
use crate::channels::notes::named_in;

const MINUTE: Duration = Duration::from_secs(60);

impl Community {
    /// Has the operator of the server change where `name` is, a second after
    /// the last thing.
    pub(super) fn done(&self, name: &str, change: MemberChange) -> ByOperator {
        self.clock.advance(SECOND);
        ByOperator {
            channel: self.room.clone(),
            service: user("usir-service"),
            user: user(name),
            change,
            at: self.clock.now(),
        }
    }

    /// An event with which `sender` gives the channel the name `name`, in
    /// place of `before`.
    fn renamed(&self, sender: &str, name: &str, before: Option<&str>) -> RoomEvent {
        let id = format!("{sender} says {name:?} after {before:?}");
        RoomEvent {
            state_key: Some(String::new()),
            replaces: before.map(|before| ReplacedState {
                event_id: EventId::new("$before"),
                content: Some(json!({ "name": before })),
            }),
            ..self.event(&id, sender, "m.room.name", json!({ "name": name }))
        }
    }
}

impl Phone {
    pub(super) async fn notes(&self, done: &[ByOperator]) {
        self.channels.note(&self.room, done).await.unwrap();
    }

    /// What there is, with how many somebody did something to in place of
    /// their names.
    async fn stands_in_numbers(&self) -> Vec<String> {
        let messages = self.messages().await;
        let number = |message| match named_in(message) {
            named if named.is_empty() => in_words(message),
            named => named.len().to_string(),
        };
        messages.iter().map(number).collect()
    }

    /// Hears of `events`, before which something is missing.
    pub(super) async fn hears(&self, gap: TimelineGap, events: &[&RoomEvent]) {
        let gap = SyncItem::Gap {
            room_id: self.room.clone(),
            gap,
        };
        let events = events.iter().map(|event| SyncItem::Timeline((*event).clone()));
        self.hear(&iter::once(gap).chain(events).collect::<Vec<_>>()).await;
    }
}

#[tokio::test]
async fn a_line_says_what_the_operator_did() {
    use MemberChange::{Banned, Invited, Removed};
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("hello").await;
    alice.sync().await;
    let activity = async || {
        let conversation = alice.archive.conversation(&alice.conversation()).await;
        conversation.unwrap().unwrap().last_activity
    };
    let before = activity().await;

    // Whoever comes or goes in the same minutes is in one line.
    community.clock.advance(MINUTE);
    let done = [
        community.done("carol", Removed),
        community.done("dave", Banned),
        community.done("erin", Removed),
        community.done("frank", Invited),
    ];
    let shown = ["…", "hello", "Removed: carol, erin", "Banned: dave", "Invited: frank"];
    let mut all = Vec::new();
    for _ in 0..2 {
        alice.notes(&done).await;
        assert_eq!(alice.stands().await, stand(&shown, 1, None));
        all.push(alice.messages().await);
    }
    // To hear of it again changes nothing.
    assert_eq!(all[0], all[1]);
    let [.., removed, banned, _] = all[0].as_slice() else {
        panic!("the lines")
    };
    assert_eq!(
        (removed.sent_at(), &removed.sender),
        (done[0].at, &user("usir-service"))
    );
    assert_eq!((banned.sent_at(), banned.timestamp), (done[1].at, done[1].at));
    let says = |by_operator| TimelineNote::Members {
        users: vec![user("dave")],
        change: Banned,
        by_operator,
    };
    assert_eq!(banned.note(), Some(says(true)));

    // They are no news.
    assert_eq!(alice.news().await, ["hello"]);
    assert_eq!(activity().await, before);

    // The line stays where it is, whoever else is in it.
    bob.says("bye").await;
    alice.sync().await;
    alice
        .notes(&[community.done("grace", Removed), community.done("carol", Removed)])
        .await;
    let shown = [
        "…",
        "hello",
        "Removed: carol, erin, grace",
        "Banned: dave",
        "Invited: frank",
        "bye",
    ];
    assert_eq!(alice.stands().await, stand(&shown, 2, None));
    let line = alice.messages().await.remove(2);
    assert_eq!((line.timestamp, line.sent_at()), (removed.timestamp, removed.sent_at()));
    community.clock.advance(10 * MINUTE);
    alice.notes(&[community.done("carol", Removed)]).await;
    let shown = [&shown[..], &["Removed: carol"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 2, None));

    // Whoever has seen the last line has seen all of it.
    let last = alice.messages().await.pop().unwrap().id;
    alice.channels.mark_read(&community.room, &last).await.unwrap();
    assert_eq!(alice.stands().await.1, 0);
}

/// Thousands can go at once.
#[tokio::test]
async fn a_line_names_a_hundred_at_most() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let first = community.done("somebody", MemberChange::Removed);
    let removed = |members: Range<usize>| -> Vec<_> {
        let done = members.map(|member| ByOperator {
            user: user(&format!("member{member}")),
            ..first.clone()
        });
        done.collect()
    };
    bob.says("one").await;
    alice.sync().await;
    alice.channels.send(&community.room, text("mine")).await.unwrap();
    alice.notes(&removed(0..250)).await;
    assert_eq!(
        alice.stands_in_numbers().await,
        ["…", "one", "100", "100", "50", "mine"]
    );

    // The last of them is filled up first, and nobody is there twice.
    bob.says("two").await;
    alice.sync().await;
    let shown = ["…", "one", "100", "100", "100", "two", "10", "mine"];
    for again in [90..310, 0..310] {
        alice.notes(&removed(again)).await;
        assert_eq!(alice.stands_in_numbers().await, shown);
    }
    let named: Vec<_> = alice.messages().await.iter().flat_map(named_in).collect();
    let all: Vec<_> = removed(0..310).into_iter().map(|done| done.user).collect();
    assert_eq!(named, all);
}

/// The phone may hear late of it.
#[tokio::test]
async fn a_line_goes_behind_what_there_is() {
    use MemberChange::Removed;
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let done = [community.done("carol", Removed)];
    for body in ["one", "two"] {
        bob.says(body).await;
    }
    alice.sync().await;
    // It has not gone out yet, and stays behind everything else.
    community.clock.advance(SECOND);
    alice.channels.send(&community.room, text("mine")).await.unwrap();
    community.clock.advance(SECOND);
    alice.notes(&done).await;
    let shown = ["…", "one", "two", "Removed: carol", "mine"];
    assert_eq!(alice.stands().await, stand(&shown, 0, None));
    let line = alice.messages().await.remove(3);
    assert_eq!(line.sent_at(), done[0].at);
    assert!(line.timestamp > done[0].at);

    // A server whose clock is wrong does not put it into the future.
    let late = ByOperator {
        at: community.clock.now().saturating_add(DAY),
        ..community.done("dave", Removed)
    };
    alice.notes(&[late]).await;
    let line = alice.messages().await.remove(4);
    assert_eq!(in_words(&line), "Removed: dave");
    assert!(line.timestamp <= community.clock.now());
}

#[tokio::test]
async fn nothing_says_what_the_operator_did_before_the_phone_was_there() {
    use MemberChange::Removed;
    let community = Community::new(false).await;
    let early = community.done("carol", Removed);
    // It has not heard of the channel at all.
    let alice = community.phone("alice").await;
    alice.notes(std::slice::from_ref(&early)).await;
    assert_eq!(alice.archive.conversations().await.unwrap(), []);

    community.let_in("alice");
    let late = ByOperator {
        user: user("dave"),
        at: community.clock.now(),
        ..early.clone()
    };
    alice.sync().await;
    alice.notes(std::slice::from_ref(&early)).await;
    assert_eq!(alice.stands().await, stand(&["…"], 0, None));
    alice.notes(&[early, late]).await;
    assert_eq!(alice.stands().await, stand(&["…", "Removed: dave"], 0, None));

    // The archive has the channel, but from another phone.
    let tablet = community.phone("alice").await;
    let tablet = community.app(tablet.matrix, alice.archive, alice.told, false);
    tablet.notes(&[community.done("erin", Removed)]).await;
    assert_eq!(tablet.stands().await, stand(&["…", "Removed: dave"], 0, None));
}

/// A backup from before the keys were replaced can say anything.
#[tokio::test]
async fn a_line_of_an_old_backup_is_written_anew() {
    use MemberChange::Removed;
    let community = Community::new(false).await;
    let alice = community.member("alice").await;
    let done = community.done("carol", Removed);
    alice.notes(std::slice::from_ref(&done)).await;
    let mut line = alice.messages().await.pop().unwrap();
    line.content = json!({ "org.usir.note": {
        "type": "members", "users": [user("bob")], "change": "removed", "by_operator": true,
    } });
    assert!(line.mark_from_old_backup());
    alice.archive.commit(vec![Mutation::PutMessage(line)]).await.unwrap();
    alice.notes(&[done]).await;
    assert_eq!(alice.stands().await, stand(&["…", "Removed: carol"], 0, None));
}

#[tokio::test]
async fn a_channel_says_that_it_has_another_name() {
    let name = |name: &str| StateEvent::new("m.room.name", json!({ "name": name }));
    let community = Community::with(false, "chat", vec![name("General")]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    community.clock.advance(SECOND);
    community
        .service
        .send_state(&community.room, name("Books"))
        .await
        .unwrap();
    bob.says("two").await;
    alice.sync().await;
    let shown = ["…", "one", "Renamed: Books", "two"];
    assert_eq!(alice.stands().await, stand(&shown, 2, None));

    // And where it comes with what was before.
    let tablet = community.phone("alice").await;
    tablet.sync().await;
    assert_eq!(tablet.stands().await, stand(&["…"], 0, None));
    tablet.channels.fetch_older(&community.room).await.unwrap();
    let shown = stand(&shown[1..], 0, Some(Start::Beginning));
    assert_eq!(tablet.stands().await, shown);

    // Of these nobody can say so.
    let unknown = RoomEvent {
        replaces: Some(ReplacedState {
            event_id: EventId::new("$before"),
            content: None,
        }),
        ..community.renamed("usir-service", "Movies", None)
    };
    let events = [
        community.renamed("usir-service", "At first", None),
        community.renamed("usir-service", "Books", Some("Books")),
        community.renamed("usir-service", " ", Some("Books")),
        community.renamed("bob", "Bob's", Some("Books")),
        RoomEvent {
            state_key: Some("another".to_owned()),
            ..community.renamed("usir-service", "Another", Some("Books"))
        },
        RoomEvent {
            event_type: "org.example.name".to_owned(),
            ..community.renamed("usir-service", "Of something", Some("Books"))
        },
        unknown,
    ];
    tablet.hear_of(&events.each_ref()).await;
    let shown = stand(
        &["one", "Renamed: Books", "two", "Renamed: Movies"],
        0,
        Some(Start::Beginning),
    );
    assert_eq!(tablet.stands().await, shown);
}

/// Whoever writes something has seen what is before it. To change something
/// is another matter, and a server can say that anybody did it.
#[tokio::test]
async fn a_line_is_not_what_somebody_has_written() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    let content = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let encrypted = RoomEvent {
        state_key: Some(String::new()),
        ..community.event("encrypted", "alice", "m.room.encryption", content)
    };
    alice.hear_of(&[&encrypted]).await;
    assert_eq!(alice.stands().await, stand(&["…", "one", "Encrypted"], 1, None));
}

/// As a message is: there may be nothing else in what comes.
#[tokio::test]
async fn a_line_is_something_to_see() {
    let name = |name: &str| StateEvent::new("m.room.name", json!({ "name": name }));
    let community = Community::with(false, "chat", vec![name("General")]).await;
    let bob = community.member("bob").await;
    bob.says("one").await;
    let many_come = || (0..60).for_each(|_| community.let_in("carol"));
    many_come();
    let renames = community.service.send_state(&community.room, name("Books"));
    renames.await.unwrap();
    many_come();
    community.let_in("alice");
    let alice = community.phone("alice").await;
    alice.sync().await;
    alice.channels.fetch_older(&community.room).await.unwrap();
    assert_eq!(alice.stands().await, stand(&["…", "Renamed: Books"], 0, None));
    let asked = community.server.pages_of(&community.room, &alice.me).unwrap();
    assert_eq!(asked.len(), 1);

    // What has not gone out yet stays behind it.
    alice.channels.send(&community.room, text("mine")).await.unwrap();
    let event = community.renamed("usir-service", "Movies", Some("Books"));
    alice.hear_of(&[&event]).await;
    let shown = ["…", "Renamed: Books", "Renamed: Movies", "mine"];
    assert_eq!(alice.stands().await, stand(&shown, 0, None));
}

/// Also when there is nothing but the line after what is missing.
#[tokio::test]
async fn a_line_that_comes_again_stays_where_it_is() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = community.member("alice").await;
    bob.says("one").await;
    alice.sync().await;
    let events = [
        community.renamed("usir-service", "Books", Some("General")),
        community.text("two", "bob"),
        {
            community.clock.advance(MINUTE);
            community.renamed("usir-service", "Movies", Some("Books"))
        },
    ];
    alice.hears(TimelineGap::new("gap"), &[&events[0]]).await;
    let shown = ["…", "one", "…", "Renamed: Books"];
    assert_eq!(alice.stands().await, stand(&shown, 1, None));
    let all = alice.messages().await;
    alice.hears(TimelineGap::new("gap"), &[&events[0]]).await;
    assert_eq!(alice.messages().await, all);

    alice.hear_of(&[&events[1], &events[2]]).await;
    let shown = [&shown[..], &["two", "Renamed: Movies"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 2, None));
    let all = alice.messages().await;
    alice.hears(TimelineGap::new("gap"), &events.each_ref()).await;
    assert_eq!(alice.messages().await, all);
    for from in 0..3 {
        let again: Vec<_> = events[from..].iter().collect();
        alice.hear_of(&again).await;
        assert_eq!(alice.messages().await, all, "{from}");
    }

    // Something can be missing before a message that comes only now.
    let before = community.text("before", "bob");
    alice.hears(TimelineGap::new("another"), &[&before, &events[2]]).await;
    let shown = [
        "…",
        "one",
        "…",
        "Renamed: Books",
        "two",
        "…",
        "before",
        "Renamed: Movies",
    ];
    assert_eq!(alice.stands().await, stand(&shown, 3, None));
}

/// What is missing behind a line goes no further back than to there, and what
/// comes from before that is missing elsewhere.
#[tokio::test]
async fn nothing_is_asked_for_twice_because_of_a_line() {
    let name = |name: &str| StateEvent::new("m.room.name", json!({ "name": name }));
    let community = Community::with(false, "chat", vec![name("General")]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    community.clock.advance(SECOND);
    community
        .service
        .send_state(&community.room, name("Books"))
        .await
        .unwrap();
    alice.sync().await;
    bob.says("two").await;
    let three = community.text("three", "bob");
    alice.hears(TimelineGap::whole_timeline(), &[&three]).await;
    let shown = ["…", "one", "Renamed: Books", "…", "three"];
    assert_eq!(alice.stands().await, stand(&shown, 2, None));

    let gap = alice.messages().await.remove(3).id;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    let shown = ["one", "Renamed: Books", "two", "three"];
    assert_eq!(alice.stands().await, stand(&shown, 3, Some(Start::Beginning)));
    let asked = community.server.pages_of(&community.room, &alice.me).unwrap();
    assert_eq!(asked.len(), 1);
}
