// SPDX-License-Identifier: AGPL-3.0-only

//! What came late to the server of a phone, because the servers could not
//! reach each other for a while.

use super::*;

impl Community {
    /// The server of `phone` cannot reach the others from now on.
    fn cuts_off(&self, phone: &Phone) {
        self.server.cut_off(&self.room, &[&phone.me]).unwrap();
    }

    /// The servers reach each other again. The last message of each side comes
    /// to the other by itself.
    fn reconnects(&self) {
        self.server.reconnect(&self.room, 1).unwrap();
    }

    /// Both write in turns, "1" to "3" each. There was nothing for a while
    /// before.
    async fn talk(&self, one: &Phone, other: &Phone) {
        self.clock.advance(60 * SECOND);
        for n in 1..=3 {
            for phone in [one, other] {
                phone.says(&format!("{} {n}", phone.me.localpart().unwrap())).await;
            }
        }
    }
}

impl Phone {
    /// The messages that say when they were sent, since they are not there.
    async fn moved(&self) -> Vec<String> {
        let messages = self.messages().await;
        let moved = messages.iter().filter(|message| message.marks().sent_at.is_some());
        moved.map(in_words).collect()
    }

    /// Asks for all that is missing, from the latest on.
    pub(super) async fn fills_all(&self) {
        for _ in 0..100 {
            let messages = self.messages().await;
            let Some(gap) = messages.iter().rfind(|message| message.marks().gap.is_some()) else {
                return;
            };
            self.fills(&gap.id).await;
        }
        panic!("the gaps do not end");
    }

    /// Makes one request for what is missing at `gap`, for that many events.
    pub(super) async fn fills_page(&self, gap: &MessageId, size: usize) {
        self.channels.inner.fill_page(&self.room, gap, size).await.unwrap();
    }

    /// The gaps, the latest last.
    pub(super) async fn gaps_here(&self) -> Vec<MessageId> {
        let mut messages = self.messages().await;
        messages.retain(|message| message.marks().gap.is_some());
        messages.into_iter().map(|gap| gap.id).collect()
    }
}

#[tokio::test]
async fn what_was_written_elsewhere_is_there_for_whoever_looks_back() {
    let online = ["carol 1", "carol 2", "carol 3", "bob 1", "bob 2", "bob 3"];
    let offline = ["bob 1", "carol 1", "bob 2", "carol 2", "carol 3", "bob 3"];
    for (is_online, expected, moved) in [(true, online, &online[3..]), (false, offline, &offline[4..5])] {
        let community = Community::new(false).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let carol = community.member("carol").await;
        carol.says("one").await;
        alice.sync().await;
        community.cuts_off(&bob);
        community.talk(&bob, &carol).await;
        if is_online {
            alice.sync().await;
        }
        community.reconnects();
        alice.sync().await;
        let (here, unread) = if is_online { (4, 5) } else { (1, 2) };
        let known = [&["one"], &expected[..here - 1]].concat();
        let shown = [&["…"], &known[..], &["…", "bob 3"]].concat();
        assert_eq!(alice.stands().await, stand(&shown, unread, None));

        alice.fills(&alice.gap_after(known[here - 1]).await).await;
        let shown = [&["…", "one"], &expected[..]].concat();
        assert_eq!(alice.stands().await, stand(&shown, 7, None));
        assert_eq!(alice.moved().await, moved);
    }
}

/// Each gap has what is missing there, and whoever has read what follows has
/// read that as well.
#[tokio::test]
async fn what_came_late_is_unread_behind_what_was_read() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let mut said = Vec::new();
    for body in ["one", "two"] {
        said.push(carol.says(body).await);
        community.cuts_off(&bob);
        for n in 1..=3 {
            bob.says(&format!("{body} {n}")).await;
        }
        alice.sync().await;
        community.reconnects();
        alice.sync().await;
    }
    alice.marks_read(&said[1]).await;
    let shown = ["…", "one", "…", "one 3", "two", "…", "two 3"];
    assert_eq!(alice.stands().await, stand(&shown, 1, None));
    alice.fills(&alice.gap_after("one").await).await;
    let shown = ["…", "one", "one 1", "one 2", "one 3", "two", "…", "two 3"];
    assert_eq!(alice.stands().await, stand(&shown, 1, None));
    alice.fills(&alice.gap_after("two").await).await;
    let shown = [&shown[..6], &["two 1", "two 2", "two 3"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 3, None));
    assert_eq!(alice.news().await, ["two 1", "two 2", "two 3"]);
}

/// The server of a new login does not know what the phone has. It has got the
/// messages because somebody else asked.
#[tokio::test]
async fn whoever_logs_in_again_finds_what_came_late() {
    finds_what_came_late(&["bob 1", "bob 2", "bob 3"]).await;
    // The first one is older than all that the phone has.
    finds_what_came_late(&["bob 0", "bob 1", "bob 2", "bob 3"]).await;
}

async fn finds_what_came_late(late: &[&str]) {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    if late[0] == "bob 0" {
        community.cuts_off(&bob);
        bob.says(late[0]).await;
    }
    carol.says("one").await;
    alice.sync().await;
    alice.fills_all().await;
    community.cuts_off(&bob);
    community.talk(&bob, &carol).await;
    alice.sync().await;
    community.reconnects();
    carol.sync().await;
    carol.fills_all().await;
    community.clock.advance(60 * SECOND);
    carol.says("two").await;
    community.clock.advance(SECOND);

    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    let known = ["one", "carol 1", "carol 2", "carol 3"];
    let start = Some(Start::Beginning);
    assert_eq!(alice.stands().await, stand(&[&known[..], &["…"]].concat(), 4, start));
    alice.fills(&alice.gap_after("carol 3").await).await;
    let shown = [&known[..], late, &["two"]].concat();
    let unread = u32::try_from(shown.len()).unwrap();
    assert_eq!(alice.stands().await, stand(&shown, unread, start));
    assert_eq!(alice.moved().await, late);
}

/// An own message that was deleted before the phone heard where it is stands
/// where the phone has put it. That says nothing about what came late.
#[tokio::test]
async fn a_deleted_message_says_nothing_about_what_came_late() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    carol.says("before").await;
    alice.sync().await;
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    carol.says("one").await;
    community.cuts_off(&bob);
    bob.says("late").await;
    let own = alice.writes("own").await;
    alice.sends_out().await;
    let event = alice
        .archive
        .message(&alice.conversation(), &own)
        .await
        .unwrap()
        .unwrap()
        .event_id
        .unwrap();
    community.clock.advance(3600 * SECOND);
    community.service.redact(&community.room, &event).await.unwrap();
    carol.says("two").await;
    alice.sync().await;
    let shown = ["…", "before", "…", "recalled by Operator", "one", "two"];
    assert_eq!(alice.stands().await.0, shown);

    community.reconnects();
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    // The page has the deleted one, and not "one".
    alice.fills_page(&alice.gap_after("two").await, 4).await;
    assert_eq!(alice.stands().await.0, [&shown[..], &["late"]].concat());
}

/// What is missing at an older gap comes there, and is not asked for again.
#[tokio::test]
async fn a_page_fills_all_the_gaps_that_it_goes_over() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let mut said = 0;
    for _ in 0..3 {
        community.clock.advance(60 * SECOND);
        for _ in 0..15 {
            said += 1;
            carol.says(&said.to_string()).await;
        }
        alice.sync().await;
    }
    community.cuts_off(&bob);
    for body in ["late", "later"] {
        bob.says(body).await;
    }
    community.reconnects();
    bob.fills_all().await;
    carol.fills_all().await;
    carol.says("46").await;

    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    let numbers = |from: usize, to: usize| (from..=to).map(|n| n.to_string()).collect::<Vec<_>>();
    let gap = || vec!["…".to_owned()];
    let latest = [6, 21, 36].map(|from| [gap(), numbers(from, from + 9)].concat());
    let shown = [latest.concat(), gap()].concat();
    let (before, unread, _) = alice.stands().await;
    assert_eq!((before, unread), (shown, 30));

    alice.fills(&alice.gap_after("45").await).await;
    let late = ["late", "later", "46"].map(str::to_owned).to_vec();
    let shown = [numbers(1, 45), late].concat();
    assert_eq!(alice.stands().await, (shown, 48, Some(Start::Beginning)));
    assert_eq!(community.server.pages_of(&community.room, &alice.me).unwrap().len(), 1);
}

/// A page brings some of what came late before the sync does. The others go
/// there as well, which says nothing about what is missing further back.
#[tokio::test]
async fn a_page_can_be_quicker_than_the_sync() {
    is_quicker_than_the_sync(true).await;
    is_quicker_than_the_sync(false).await;
}

async fn is_quicker_than_the_sync(asks_for_the_latest_first: bool) {
    let community = Community::new(false).await;
    let (bob, carol) = (community.member("bob").await, community.member("carol").await);
    community.let_in("alice");
    carol.says("before").await;
    community.cuts_off(&bob);
    for n in 1..=5 {
        bob.says(&format!("late {n}")).await;
    }
    for body in ["one", "two"] {
        carol.says(body).await;
    }
    let alice = community.phone("alice").await;
    alice.sync().await;
    community.reconnects();
    let whole = alice.gaps_here().await.swap_remove(0);
    alice.fills_page(&whole, 4).await;
    let shown = ["…", "late 4", "late 5", "one", "two"];
    assert_eq!(alice.stands().await, stand(&shown, 0, None));

    carol.says("three").await;
    alice.sync().await;
    let shown = [&shown[..], &["…", "three"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 1, None));
    let between = alice.gap_after("two").await;
    alice.fills_page(&between, 2).await;
    let known = ["late 4", "late 5", "one", "two", "three"];
    let shown = [&["…", "…", "late 3"], &known[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 1, None));
    assert_eq!(alice.gaps_here().await, [whole.clone(), between.clone()]);
    let (asks, shown, start) = match asks_for_the_latest_first {
        true => ([between, whole], ["…", "late 1", "late 2", "late 3"], None),
        false => (
            [whole, between],
            ["before", "late 1", "late 2", "…"],
            Some(Start::Beginning),
        ),
    };
    alice.fills(&asks[0]).await;
    let last = if start.is_some() { &["late 3"][..] } else { &[] };
    let shown = [&shown[..], last, &known[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 1, start));
    alice.fills(&asks[1]).await;
    let shown = [&["before", "late 1", "late 2", "late 3"], &known[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 1, Some(Start::Beginning)));
}

/// Those from before the channel was encrypted stay so.
#[tokio::test]
async fn what_goes_further_back_is_as_it_was_there() {
    let mut community = Community::new(false).await;
    let (bob, mut carol) = (community.member("bob").await, community.member("carol").await);
    community.let_in("alice");
    community.cuts_off(&bob);
    for n in 1..=3 {
        bob.says(&format!("late {n}")).await;
    }
    community.clock.advance(SECOND);
    let encryption = StateEvent::new("m.room.encryption", json!({ "algorithm": "m.megolm.v1.aes-sha2" }));
    community.service.send_state(&community.room, encryption).await.unwrap();
    let space = community.space.clone();
    community.rule = KeyRule::Community { space };
    carol.rule = community.rule.clone();
    carol.sync().await;
    carol.says("closed").await;
    let alice = community.phone("alice").await;
    alice.sync().await;
    community.reconnects();
    let whole = alice.gaps_here().await.swap_remove(0);
    alice.fills_page(&whole, 4).await;
    let shown = ["…", "late 2", "late 3", "Encrypted", "KeyMissing"];
    assert_eq!(alice.stands().await, stand(&shown, 0, None));
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&[&shown[..], &["…"]].concat(), 0, None));
    alice.fills(&alice.gaps_here().await.pop().unwrap()).await;
    let shown = [&["…", "late 1"], &shown[1..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 0, None));
}

/// What a page goes over has all that is there now, but not what came to the
/// server between two syncs and has its place further back.
#[tokio::test]
async fn a_page_leaves_what_may_be_further_back() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    community.cuts_off(&bob);
    for body in ["late 1", "late 2"] {
        bob.says(body).await;
    }
    let mut said = Vec::new();
    for n in 1..=8 {
        said.push(n.to_string());
        carol.says(&said[n - 1]).await;
    }
    let said: Vec<&str> = said.iter().map(String::as_str).collect();
    alice.sync().await;
    community.reconnects();
    alice.sync().await;
    let shown = [&["…"], &said[..], &["…", "late 2"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 9, None));

    let alice = community.log_in_again(alice).await;
    carol.says("later").await;
    alice.sync().await;
    let whole = alice.gaps_here().await.pop().unwrap();
    alice.fills_page(&whole, 5).await;
    let shown = [&shown[..], &["later"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 10, None));
    alice.fills(&alice.gap_after("8").await).await;
    let shown = [&["…"], &said[..], &["late 1", "late 2", "later"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 11, None));
}

/// One that came late is behind some that the server has after it, and does not
/// say where the others go.
#[tokio::test]
async fn what_came_late_does_not_lead_astray() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    carol.says("one").await;
    alice.sync().await;
    carol.says("two").await;
    community.cuts_off(&bob);
    bob.says("late").await;
    let mut said = Vec::new();
    for n in 1..=12 {
        said.push(n.to_string());
        carol.says(&said[n - 1]).await;
    }
    let said: Vec<&str> = said.iter().map(String::as_str).collect();
    alice.sync().await;
    community.reconnects();
    alice.sync().await;
    let shown = [&["…", "one", "…"], &said[2..], &["late"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 12, None));

    let alice = community.log_in_again(alice).await;
    carol.says("later").await;
    alice.sync().await;
    let whole = alice.gaps_here().await.pop().unwrap();
    alice.fills(&whole).await;
    let shown = [&["one", "two"], &said[..], &["late", "later"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 16, Some(Start::Beginning)));
}

/// What somebody has deleted elsewhere is gone also when that came late.
#[tokio::test]
async fn whoever_logs_in_again_hears_what_was_deleted() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let oops = bob.says("oops").await;
    carol.says("one").await;
    alice.sync().await;
    alice.fills_all().await;
    community.cuts_off(&bob);
    community.clock.advance(SECOND);
    bob.matrix.redact(&community.room, &oops).await.unwrap();
    bob.says("late").await;
    carol.says("two").await;
    alice.sync().await;
    let start = Some(Start::Beginning);
    assert_eq!(alice.stands().await, stand(&["oops", "one", "two"], 3, start));
    community.reconnects();
    carol.sync().await;
    carol.fills_all().await;

    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    alice.fills_all().await;
    let shown = ["recalled by Sender", "one", "two", "late"];
    assert_eq!(alice.stands().await, stand(&shown, 3, start));
}

/// One that came late is behind some that the server has after it, and does not
/// say either where older ones go that the phone has never had.
#[tokio::test]
async fn what_came_late_does_not_say_where_older_ones_go() {
    let community = Community::new(false).await;
    let (bob, carol) = (community.member("bob").await, community.member("carol").await);
    carol.says("before").await;
    let alice = community.member("alice").await;
    community.server.refuse_gaps();
    alice.fills(&alice.gaps_here().await.swap_remove(0)).await;
    community.cuts_off(&bob);
    bob.says("late").await;
    carol.says("one").await;
    alice.sync().await;
    community.reconnects();
    alice.sync().await;
    let shown = stand(&["one", "late"], 2, Some(Start::Deleted));
    assert_eq!(alice.stands().await, shown);

    let alice = community.log_in_again(alice).await;
    carol.says("two").await;
    alice.sync().await;
    alice.fills(&alice.gap_after("late").await).await;
    let shown = ["before", "one", "late", "two"];
    assert_eq!(alice.stands().await, stand(&shown, 3, Some(Start::Beginning)));
}

/// What the user has sent while the servers did not reach each other comes to
/// their own server before some that are older. It goes between those, although
/// it is missing further back.
#[tokio::test]
async fn an_own_message_goes_among_those_that_came_late() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("0").await;
    alice.sync().await;
    community.cuts_off(&bob);
    community.clock.advance(60 * SECOND);
    bob.says("late").await;
    alice.writes("mine").await;
    assert_eq!(alice.sends_out().await, []);
    community.reconnects();
    let last: Vec<_> = (1..10).map(|n| n.to_string()).collect();
    let last: Vec<_> = last.iter().map(String::as_str).collect();
    for body in &last {
        bob.says(body).await;
    }
    alice.sync().await;
    let shown = [&["…", "0", "…", "late"], &last[..], &["mine"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 10, None));

    let alice = community.log_in_again(alice).await;
    bob.says("10").await;
    alice.sync().await;
    alice.fills(&alice.gap_after("mine").await).await;
    let shown = [&["0", "late", "mine"], &last[..], &["10"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 11, Some(Start::Beginning)));
}

/// The first sync of a login begins with one that came late, where something is
/// missing already. More can be missing there by now.
#[tokio::test]
async fn a_first_sync_can_begin_in_a_gap() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    carol.says("0").await;
    alice.sync().await;
    community.cuts_off(&bob);
    for body in ["1", "2", "3"] {
        carol.says(body).await;
    }
    for body in ["late", "later"] {
        bob.says(body).await;
    }
    let last: Vec<_> = (4..14).map(|n| n.to_string()).collect();
    let last: Vec<_> = last.iter().map(String::as_str).collect();
    for body in &last {
        carol.says(body).await;
    }
    alice.sync().await;
    let shown = [&["…", "0", "…"], &last[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 11, None));
    community.reconnects();

    let alice = community.log_in_again(alice).await;
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    let all_before = items.into_iter().find_map(|item| match item {
        SyncItem::Gap { gap, .. } => Some(gap),
        _ => None,
    });
    let mut latest = community.server.everything_in(&community.room, &alice.matrix).unwrap();
    let later = latest.iter().position(|event| event.content["body"] == "later");
    let latest = latest.split_off(later.unwrap());
    alice
        .hears(all_before.unwrap(), &latest.iter().collect::<Vec<_>>())
        .await;
    let shown = [&["…", "0", "…", "later"], &last[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 12, None));
    alice.fills_all().await;
    let shown = [&["0", "1", "2", "3", "late", "later"], &last[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 16, Some(Start::Beginning)));
}

/// The app ended before it had noted how far it was, and the user had fetched
/// by then what a server had missed.
#[tokio::test]
async fn what_a_server_had_missed_is_not_missing_again() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("0").await;
    alice.sync().await;
    community.cuts_off(&bob);
    for body in ["1", "2"] {
        bob.says(body).await;
    }
    community.reconnects();
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    alice.hear(&items).await;
    assert_eq!(alice.stands().await.0, ["…", "0", "…", "2"]);

    alice.fills(&alice.gap_after("0").await).await;
    let there = alice.stands().await;
    assert_eq!(there.0, ["…", "0", "1", "2"]);
    alice.hear(&items).await;
    assert_eq!(alice.stands().await, there);
}

/// What a sync left out is missing up to one that came late. The page that
/// brings it has that one too, and what the server has after it.
#[tokio::test]
async fn what_came_late_does_not_part_a_page() {
    for size in [1, 2, 3, 4, 1000] {
        let community = Community::new(false).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let carol = community.member("carol").await;
        carol.says("0").await;
        community.cuts_off(&bob);
        let alice = community.log_in_again(alice).await;
        alice.sync().await;
        assert_eq!(alice.stands().await, stand(&["…"], 0, None));
        bob.says("1").await;
        // The clock of that server is fast.
        let now = community.clock.now();
        community.clock.set(now + 60 * SECOND);
        bob.says("late").await;
        community.clock.set(now + SECOND);
        alice.writes("mine").await;
        assert_eq!(alice.sends_out().await, []);
        carol.says("2").await;
        community.reconnects();
        alice.sync().await;
        assert_eq!(alice.stands().await.0, ["…", "late", "mine"]);

        while let Some(gap) = alice.gaps_here().await.pop() {
            alice.fills_page(&gap, size).await;
        }
        assert_eq!(alice.stands().await.0, ["0", "1", "mine", "2", "late"], "{size}");
    }
}
