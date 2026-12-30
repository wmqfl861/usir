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
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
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
    let shown = [&known[..], &["bob 1", "bob 2", "bob 3", "two"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 8, start));
    assert_eq!(alice.moved().await, ["bob 1", "bob 2", "bob 3"]);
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
