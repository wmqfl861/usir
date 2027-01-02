// SPDX-License-Identifier: AGPL-3.0-only

//! Where the messages of the user are among the others: at first where the
//! phone puts them, and then where the server has them.

use super::*;

impl Phone {
    /// Takes in `items`, which the server put together a while ago.
    async fn hears_late(&self, items: &[SyncItem]) {
        self.hear(items).await;
        self.matrix.taken(self.matrix.position()).await.unwrap();
    }

    /// The gap in front of the first message.
    async fn first_gap(&self) -> MessageId {
        let first = self.messages().await.swap_remove(0);
        assert!(first.marks().gap.is_some());
        first.id
    }

    async fn unread(&self) -> u32 {
        self.archive.unread(&self.conversation()).await.unwrap()
    }
}

/// `items` as a server says them whose clock goes differently, by that many
/// milliseconds.
fn with_other_times(mut items: Vec<SyncItem>, by: i64) -> Vec<SyncItem> {
    for item in &mut items {
        if let SyncItem::Timeline(event) = item {
            event.origin_server_ts = Timestamp::from_millis(event.origin_server_ts.as_millis() + by);
        }
    }
    items
}

#[tokio::test]
async fn what_has_not_gone_yet_stays_behind_what_comes() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    alice.writes("one").await;
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.sends_out().await, []);
    community.server.refuse_messages(None);
    let two = alice.writes("two").await;
    let written = community.clock.now();
    alice.writes("three").await;
    for body in ["b0", "b1"] {
        bob.says(body).await;
    }
    alice.sync().await;
    // What does not go by itself stays where it is.
    let shown = ["one (M_FORBIDDEN)", "b0", "b1", "two (sending)", "three (sending)"];
    assert_eq!(alice.shows().await, shown);
    assert_eq!(alice.unread().await, 2);
    let moved = alice.message(&two).await;
    assert!(moved.timestamp > written);
    assert_eq!(moved.sent_at(), written);

    // Something is missing in between.
    for n in 2..14 {
        bob.says(&format!("b{n}")).await;
    }
    alice.sync().await;
    let latest: Vec<_> = (4..14).map(|n| format!("b{n}")).collect();
    let with_gap = |own: [&str; 2]| {
        let latest = latest.iter().map(String::as_str);
        let before = ["one (M_FORBIDDEN)", "b0", "b1", "…"].into_iter();
        before.chain(latest).chain(own).map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(alice.shows().await, with_gap(["two (sending)", "three (sending)"]));
    assert_eq!(alice.unread().await, 12);
    assert_eq!(alice.sends_out().await, []);
    for _ in 0..2 {
        assert_eq!(alice.shows().await, with_gap(["two", "three"]));
        alice.sync().await;
    }
    let gap = alice.gap_after("b1").await;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    let all: Vec<_> = (0..14).map(|n| format!("b{n}")).collect();
    let all: Vec<_> = all.iter().map(String::as_str).chain(["two", "three"]).collect();
    assert_eq!(alice.shows().await[1..], all);
    assert_eq!(alice.unread().await, 14);
    assert_eq!(community.has(&bob).await, all);
}

/// The server had put its answer together before the message came there.
#[tokio::test]
async fn a_message_that_went_meanwhile_is_behind_what_comes() {
    for (said, waits) in [(3, 0), (3, 90), (12, 0), (12, 90)] {
        let community = Community::new(true).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        for n in 0..said {
            bob.says(&format!("b{n}")).await;
        }
        let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        community.clock.advance(Duration::from_secs(waits));
        alice.hears_late(&items).await;
        let came: Vec<_> = (said.max(10) - 10..said).map(|n| format!("b{n}")).collect();
        let came: Vec<_> = came.iter().map(String::as_str).collect();
        let shown: Vec<&str> = match (waits, said > 10) {
            (0, _) => [&came[..], &["one"]].concat(),
            // It may be among what is missing, or never come.
            (_, false) => [&["one"], &came[..]].concat(),
            (_, true) => [&["one", "…"], &came[..]].concat(),
        };
        assert_eq!(alice.shows().await, shown, "{said} {waits}");
        assert_eq!(alice.unread().await, u32::try_from(came.len()).unwrap());

        // The next one says where it is.
        bob.says("later").await;
        alice.sync().await;
        assert_eq!(
            alice.shows().await,
            [&came[..], &["one", "later"]].concat(),
            "{said} {waits}"
        );
        assert_eq!(alice.unread().await, u32::try_from(came.len()).unwrap() + 1);
        assert!(!alice.message(&one).await.marks().unplaced);
        if said > 10 {
            let gap = alice.first_gap().await;
            alice.channels.fill_gap(&community.room, &gap).await.unwrap();
        }
        let all: Vec<_> = (0..said).map(|n| format!("b{n}")).collect();
        let all: Vec<_> = all.iter().map(String::as_str).chain(["one", "later"]).collect();
        assert_eq!(alice.shows().await, all, "{said} {waits}");
    }
}

/// The app was closed right after the server had taken it, or before anybody
/// knew that.
#[tokio::test]
async fn a_message_that_went_long_ago_may_be_among_what_is_missing() {
    for is_confirmed in [true, false] {
        for has_ended in [false, true] {
            let community = Community::new(true).await;
            let (mut alice, bob) = (community.member("alice").await, community.member("bob").await);
            bob.says("before").await;
            community.server.lose_answers_to_messages(!is_confirmed);
            let one = alice.writes("one").await;
            assert_eq!(alice.sends_out().await.is_empty(), is_confirmed);
            community.server.lose_answers_to_messages(false);
            community.clock.advance(HOUR);
            for n in 0..12 {
                bob.says(&format!("b{n}")).await;
            }
            if has_ended {
                alice = community.reopen(alice).await;
            }
            alice.sync().await;
            let latest = ["b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "b10", "b11"];
            let shown = match (is_confirmed, has_ended) {
                (true, _) => [&["one", "…"], &latest[..]].concat(),
                (false, true) => [&latest[..], &["one (sending)"]].concat(),
                (false, false) => [&latest[..], &["one (waiting)"]].concat(),
            };
            assert_eq!(alice.shows().await, shown);
            assert_eq!(alice.sends_out().await, []);
            bob.says("later").await;
            alice.sync().await;
            let shown = match is_confirmed {
                true => [&["one", "…"], &latest[..], &["later"]].concat(),
                false => [&latest[..], &["one", "later"]].concat(),
            };
            assert_eq!(alice.shows().await, shown);
            assert_eq!(alice.unread().await, 11);

            let gap = match is_confirmed {
                true => alice.gap_after("one").await,
                false => alice.first_gap().await,
            };
            alice.channels.fill_gap(&community.room, &gap).await.unwrap();
            let all = [&["before", "one", "b0", "b1"], &latest[..], &["later"]].concat();
            assert_eq!(alice.shows().await, all);
            assert_eq!(alice.unread().await, 14);
            assert!(!alice.message(&one).await.marks().unplaced);
        }
    }
}

/// Once something is missing, the message may be among that.
#[tokio::test]
async fn a_message_that_just_went_goes_along_only_until_something_is_missing() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    for n in 0..12 {
        bob.says(&format!("b{n}")).await;
    }
    alice.sync().await;
    let latest = ["b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "b10", "b11"];
    assert_eq!(alice.shows().await, [&latest[..], &["one"]].concat());
    bob.says("later").await;
    alice.sync().await;
    assert_eq!(alice.shows().await, [&latest[..], &["one", "later"]].concat());
    let gap = alice.first_gap().await;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    let all = [&["one", "b0", "b1"], &latest[..], &["later"]].concat();
    assert_eq!(alice.shows().await, all);
    assert!(!alice.message(&one).await.marks().unplaced);
}

/// One that was deleted before the phone heard where it is can stand where that
/// was deleted, which says nothing about what is missing before it. Nor does it
/// in a channel where the phone does not take the word of the server for it.
#[tokio::test]
async fn a_deleted_message_does_not_hide_what_is_missing() {
    for is_believed in [true, false] {
        let community = Community::new(!is_believed).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        bob.says("before").await;
        alice.sync().await;
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await, []);
        for body in ["b0", "b1", "b2"] {
            bob.says(body).await;
        }
        let event = alice.message(&one).await.event_id.unwrap();
        community.service.redact(&community.room, &event).await.unwrap();
        // Those who come are nothing to see in a channel.
        for n in 0..8 {
            community.let_in(&format!("newcomer{n}"));
        }
        bob.says("b3").await;
        alice.sync().await;
        let gone = if is_believed {
            "recalled by Operator"
        } else {
            "one, deleted"
        };
        assert_eq!(alice.shows().await, ["before", "…", gone, "b3"]);

        // What the server has before that is in a page without the message
        // itself.
        let alice = community.log_in_again(alice).await;
        alice.sync().await;
        assert_eq!(alice.shows().await, ["before", "…", gone, "b3", "…"]);
        alice.fills_page(&alice.gap_after("b3").await, 13).await;
        // This login does not have the keys of these.
        let others = if is_believed {
            ["b0", "b1", "b2"]
        } else {
            ["KeyMissing"; 3]
        };
        let shown = [&["before", "…"], &others[..], &[gone, "b3"]].concat();
        assert_eq!(alice.shows().await, shown);
    }
}

/// Two of them with nothing in between are one, also when the message that was
/// there gets another place just now.
#[tokio::test]
async fn an_own_message_does_not_part_what_is_missing() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    // Those who come are nothing to see in a channel.
    let come = |some: std::ops::Range<u32>| some.for_each(|n| community.let_in(&format!("newcomer{n}")));
    bob.says("before").await;
    alice.sync().await;
    come(0..12);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["before", "…"]);
    come(12..17);
    alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    let alice = community.reopen(alice).await;
    come(17..22);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["before", "…", "one"]);
    let gap = alice.gap_after("before").await;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    assert_eq!(alice.shows().await, ["before", "one"]);
}

/// The order is that of the server, whatever the clock of the phone says.
#[tokio::test]
async fn the_clock_of_the_phone_does_not_change_the_order() {
    let hour = i64::try_from(HOUR.as_millis()).unwrap();
    for by in [-hour, 0, hour] {
        let community = Community::new(true).await;
        let (alice, bob) = (community.phone("alice").await, community.member("bob").await);
        let syncs = async || {
            let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
            alice.hears_late(&with_other_times(items, by)).await;
        };
        alice.matrix.bootstrap_cross_signing().await.unwrap();
        syncs().await;
        community.let_in("alice");
        syncs().await;
        alice.has_its_rule().await;
        let mut all = Vec::new();
        for round in 0..3 {
            let words = ["before", "one", "between", "two", "after"].map(|word| format!("{word}{round}"));
            bob.says(&words[0]).await;
            let one = alice.writes(&words[1]).await;
            assert_eq!(alice.sends_out().await, []);
            bob.says(&words[2]).await;
            alice.writes(&words[3]).await;
            assert_eq!(alice.sends_out().await, []);
            bob.says(&words[4]).await;
            let own = [words[1].clone(), words[3].clone()];
            assert_eq!(alice.shows().await, [&all[..], &own[..]].concat(), "{by}");

            syncs().await;
            all.extend(words);
            assert_eq!(alice.shows().await, all, "{by}");
            // She has not seen them, though two are from before hers.
            assert_eq!(alice.unread().await, 3, "{by}");
            // A clock that is ahead leaves no traces.
            let all = alice.messages().await;
            assert!(by > 0 || all.iter().all(|message| message.marks().sent_at.is_none()));
            let (one, now) = (alice.message(&one).await, community.clock.now());
            let said_at = one.sent_at().as_millis() - by;
            assert!((now.as_millis() - 5_000..now.as_millis()).contains(&said_at), "{by}");
        }
    }
}

/// How old the own messages are that have not gone says nothing about what is
/// missing in front of them.
#[tokio::test]
async fn what_waits_for_long_does_not_hide_what_is_missing() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    for body in ["one", "two", "three"] {
        alice.writes(body).await;
    }
    community.clock.advance((KEPT + 1) * DAY);
    bob.says("hello").await;
    // Those who come are nothing to see in a channel.
    for n in 0..12 {
        community.let_in(&format!("newcomer{n}"));
    }
    alice.sync().await;
    let waiting = ["one (sending)", "two (sending)", "three (sending)"];
    assert_eq!(alice.shows().await, waiting);
    let gap = alice.first_gap().await;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    assert_eq!(alice.shows().await, [&["hello"], &waiting[..]].concat());
}

/// The app has just been set up on this phone, and its first sync is not in
/// the archive yet.
#[tokio::test]
async fn a_message_can_be_the_first_of_its_channel() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (_, bob) = (community.member("alice").await, community.member("bob").await);
        bob.says("before").await;
        let alice = community.phone("alice").await;
        let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        alice.writes("one").await;
        assert_eq!(alice.shows().await, ["one (sending)"]);
        assert_eq!(alice.stands().await.2, None, "there may be more");
        alice.hears_late(&items).await;
        assert_eq!(alice.shows().await, ["one (sending)"]);
        alice.has_its_rule().await;
        assert_eq!(alice.sends_out().await, []);
        bob.says("after").await;
        alice.sync().await;
        // Nobody vouches for the phone yet.
        let of_bob = |body| if encrypted { "KeyMissing" } else { body };
        assert_eq!(alice.shows().await, ["one", of_bob("after")]);
        assert_eq!(alice.unread().await, 1);
        alice.channels.fetch_older(&community.room).await.unwrap();
        assert_eq!(alice.shows().await, [of_bob("before"), "one", of_bob("after")]);
    }
}

/// The server does not know what did not go. What came around it is in one
/// piece there.
#[tokio::test]
async fn what_did_not_go_can_be_between_two_gaps() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    alice.fills_all().await;
    bob.says("two").await;
    for _ in 0..12 {
        community.let_in("carol");
    }
    alice.sync().await;
    community.server.refuse_messages(Some(forbidden()));
    alice.writes("mine").await;
    assert_eq!(alice.sends_out().await, []);
    community.server.refuse_messages(None);
    bob.says("three").await;

    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    assert_eq!(alice.shows().await, ["one", "…", "mine (M_FORBIDDEN)", "…"]);
    let gap = alice.messages().await.pop().unwrap().id;
    alice.fills(&gap).await;
    assert_eq!(alice.shows().await, ["one", "mine (M_FORBIDDEN)", "two", "three"]);
}

/// Two logins can miss the same without its being one place.
#[tokio::test]
async fn what_two_logins_miss_stays_apart() {
    let community = Community::new(false).await;
    community.let_in("alice");
    let alice = community.phone("alice").await;
    alice.sync().await;
    community.server.refuse_messages(Some(forbidden()));
    alice.writes("mine").await;
    assert_eq!(alice.sends_out().await, []);
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "mine", "…"], 0, None));
    let gaps: Vec<_> = alice
        .messages()
        .await
        .iter()
        .map(|message| message.marks().gap)
        .collect();
    assert_eq!(gaps[0], gaps[2]);
}
