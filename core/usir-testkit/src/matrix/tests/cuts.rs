// SPDX-License-Identifier: AGPL-3.0-only

//! Servers that cannot reach each other for a while
//! ([`FakeMatrix::cut_off`]).

use std::slice;

use super::*;

/// Alice and Bob in a room without encryption, each with one device and on a
/// server of their own.
struct Two {
    server: FakeMatrix,
    alice: FakeMatrixClient,
    bob: FakeMatrixClient,
    room: RoomId,
}

impl Two {
    async fn new() -> Self {
        let server = FakeMatrix::new("fake.usir.test");
        let alice = server.logged_in_client("alice").await;
        let bob = server.logged_in_client("bob").await;
        let request = CreateRoom {
            encrypted: false,
            invite: vec![UserId::new("@bob:fake.usir.test")],
            ..Default::default()
        };
        let room = alice.create_room(request).await.unwrap();
        bob.join(&room).await.unwrap();
        for client in [&alice, &bob] {
            client.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
            client.sync_once(Duration::ZERO).await.unwrap();
        }
        Self {
            server,
            alice,
            bob,
            room,
        }
    }

    fn cut_off(&self) {
        let alice = UserId::new("@alice:fake.usir.test");
        self.server.cut_off(&self.room, &[&alice]).unwrap();
    }

    async fn says(&self, client: &FakeMatrixClient, body: &str) -> EventId {
        let content = json!({ "msgtype": "m.text", "body": body });
        let sent = client.send_message(&self.room, "m.room.message", content).await;
        sent.unwrap()
    }

    /// `client` writes `<name>0` and so on, `count` messages.
    async fn says_all(&self, client: &FakeMatrixClient, name: &str, count: usize) {
        for n in 0..count {
            self.says(client, &format!("{name}{n}")).await;
        }
    }

    /// What the next sync of `client` gives: the gap, and the messages.
    async fn sync(&self, client: &FakeMatrixClient) -> (Option<TimelineGap>, Vec<String>) {
        let items = client.sync_once(Duration::ZERO).await.unwrap();
        let gap = items.iter().find_map(|item| match item {
            SyncItem::Gap { gap, .. } => Some(gap.clone()),
            _ => None,
        });
        let events = items.into_iter().filter_map(|item| match item {
            SyncItem::Timeline(event) => Some(event),
            _ => None,
        });
        (gap, bodies(&events.collect::<Vec<_>>()))
    }

    /// What is missing at `gap`, page by page of `limit` at most, the latest
    /// one first.
    async fn missing(&self, client: &FakeMatrixClient, gap: &TimelineGap, limit: usize) -> Vec<Vec<String>> {
        let (mut pages, mut next) = (Vec::new(), Some(gap.clone()));
        while let Some(gap) = next {
            let page = client.fill_gap(&self.room, &gap, limit).await.unwrap();
            if !page.events.is_empty() {
                pages.push(bodies(&page.events));
            }
            next = page.left;
        }
        pages
    }
}

/// What the messages among `events` say.
fn bodies(events: &[RoomEvent]) -> Vec<String> {
    let messages = events.iter().filter(|event| event.event_type == "m.room.message");
    messages
        .map(|event| event.content["body"].as_str().unwrap().to_owned())
        .collect()
}

fn numbered(name: &str, numbers: std::ops::Range<usize>) -> Vec<String> {
    numbers.map(|n| format!("{name}{n}")).collect()
}

/// What each side writes while the two cannot reach each other stays there.
/// Afterwards the latest of it comes by itself, and the rest is in the gap in
/// front of that, whether the other was online meanwhile or not.
#[test]
fn what_was_written_elsewhere_is_in_the_gap() {
    block_on(async {
        let two = Two::new().await;
        let (alice, bob) = (&two.alice, &two.bob);
        two.says(alice, "before").await;
        assert_eq!(two.sync(bob).await, (None, vec!["before".to_owned()]));
        two.cut_off();
        let mut first = None;
        for n in 0..3 {
            let of_alice = two.says(alice, &format!("a{n}")).await;
            first.get_or_insert(of_alice);
            two.says(bob, &format!("b{n}")).await;
        }
        assert_eq!(two.sync(bob).await, (None, numbered("b", 0..3)));

        two.server.reconnect(&two.room, 1).unwrap();
        let (gap, came) = two.sync(bob).await;
        assert_eq!(came, ["a2"], "bob was online");
        let gap = gap.expect("a0 and a1 are missing");
        // His server gets them once he asks for what is missing, and not when
        // Alice does.
        let all = TimelineGap::whole_timeline();
        assert_eq!(alice.fill_gap(&two.room, &all, 5).await.unwrap().events.len(), 5);
        let first = first.unwrap();
        let unknown = bob.event(&two.room, &first).await.unwrap_err();
        assert_eq!(
            (unknown.kind, unknown.code.as_str()),
            (ErrorKind::NotFound, codes::M_NOT_FOUND)
        );
        assert_eq!(two.missing(bob, &gap, 100).await, [numbered("a", 0..2)]);
        assert_eq!(bob.event(&two.room, &first).await.unwrap().content["body"], "a0");
        let (gap, came) = two.sync(alice).await;
        assert_eq!(came, ["b2"], "alice was not");
        let gap = gap.expect("messages are missing");
        // The order is that of the room.
        let pages = [&["b1", "a2"][..], &["b0", "a1"], &["before", "a0"]];
        assert_eq!(two.missing(alice, &gap, 2).await, pages);

        // From here on all goes as before.
        two.says(alice, "after").await;
        for client in [alice, bob] {
            assert_eq!(two.sync(client).await, (None, vec!["after".to_owned()]));
        }
    });
}

/// A server gets a hundred messages from the others at a time, and a page ends
/// before the next one that it lacks.
#[test]
fn what_was_written_elsewhere_comes_a_hundred_at_a_time() {
    block_on(async {
        let two = Two::new().await;
        let (alice, bob) = (&two.alice, &two.bob);
        two.cut_off();
        two.says_all(alice, "a", 230).await;
        two.says_all(bob, "b", 120).await;
        two.says(alice, "last").await;
        two.server.reconnect(&two.room, 1).unwrap();

        let (gap, came) = two.sync(bob).await;
        assert_eq!(came, ["last"]);
        let gap = gap.unwrap();
        let first = [numbered("a", 130..230), numbered("b", 0..120)].concat();
        let pages = [first, numbered("a", 30..130), numbered("a", 0..30)];
        assert_eq!(two.missing(bob, &gap, 1000).await, pages);
        let me = UserId::new("@bob:fake.usir.test");
        let sizes = two.server.pages_of(&two.room, &me).unwrap();
        let sizes: Vec<usize> = sizes.iter().map(Vec::len).collect();
        assert_eq!(sizes, [220, 100, 30, 0]);
    });
}

/// What is missing after the servers could not reach each other twice is in
/// the gap of the time that it is from. The one that spans both has it all, and
/// what came between them.
#[test]
fn each_gap_has_what_is_missing_there() {
    block_on(async {
        let two = Two::new().await;
        let (alice, bob) = (&two.alice, &two.bob);
        let mut gaps = Vec::new();
        for (name, own) in [("first", "one"), ("second", "two")] {
            two.cut_off();
            two.says_all(alice, name, 3).await;
            two.says(bob, own).await;
            assert_eq!(two.sync(bob).await, (None, vec![own.to_owned()]));
            two.server.reconnect(&two.room, 1).unwrap();
            let (gap, came) = two.sync(bob).await;
            assert_eq!(came, numbered(name, 2..3));
            gaps.extend(gap);
        }
        assert_eq!(gaps.len(), 2);
        let both = bob.join_gaps(&gaps[0], &gaps[1]).unwrap();
        for (gap, name) in gaps.iter().zip(["first", "second"]) {
            assert_eq!(two.missing(bob, gap, 100).await, [numbered(name, 0..2)]);
        }
        let mut all = [numbered("first", 0..2), numbered("second", 0..2)].concat();
        all.push("two".to_owned());
        assert_eq!(two.missing(bob, &both, 100).await, [all]);
    });
}

/// A device that logs in after the servers could not reach each other, or
/// meanwhile, gets the state of the room, what has come since, and a gap back
/// to the beginning.
#[test]
fn devices_that_are_new_go_back_to_the_beginning() {
    block_on(async {
        let two = Two::new().await;
        let (alice, bob) = (&two.alice, &two.bob);
        two.cut_off();
        let meanwhile = two.server.logged_in_client("bob").await;
        two.says(alice, "one").await;
        two.says(bob, "two").await;
        two.says(alice, "three").await;
        let topic = StateEvent::new("m.room.topic", json!({ "topic": "tea" }));
        alice.send_state(&two.room, topic).await.unwrap();
        let whole = TimelineGap::whole_timeline();
        let own = vec!["two".to_owned()];
        assert_eq!(two.missing(bob, &whole, 100).await, slice::from_ref(&own));
        two.server.reconnect(&two.room, 1).unwrap();
        let later = two.server.logged_in_client("bob").await;
        for (device, comes) in [(&meanwhile, vec!["three".to_owned()]), (&later, Vec::new())] {
            let items = device.sync_once(Duration::ZERO).await.unwrap();
            let state = items.iter().filter_map(|item| match item {
                SyncItem::State(event) => Some(event.event_type.as_str()),
                _ => None,
            });
            let state: Vec<&str> = state.collect();
            assert!(
                state.contains(&"m.room.create") && state.contains(&"m.room.topic"),
                "{state:?}"
            );
            let timeline = items.iter().filter_map(|item| match item {
                SyncItem::Timeline(event) => Some(event.clone()),
                _ => None,
            });
            assert_eq!(bodies(&timeline.collect::<Vec<_>>()), comes);
            let gap = items.iter().find_map(|item| match item {
                SyncItem::Gap { gap, .. } => Some(gap),
                _ => None,
            });
            let all = ["one", "two", "three"].map(str::to_owned);
            assert_eq!(two.missing(device, gap.expect("what was before"), 100).await, [all]);
        }
    });
}
