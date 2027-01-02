// SPDX-License-Identifier: AGPL-3.0-only

//! What a sync leaves out, and what the phone asks the server for of that.

use usir_types::archive::MemberChange;
use usir_types::matrix::TimelineGap;

use super::sending::forbidden;
use super::work::{Entry, Where, Work};
use super::*;

impl Phone {
    /// A phone that was away while `bob` said "1" to "15", after "0".
    async fn away(community: &Community, bob: &Phone) -> Self {
        let alice = community.member("alice").await;
        bob.says("0").await;
        alice.sync().await;
        community.clock.advance(60 * SECOND);
        for body in 1..=15 {
            bob.says(&body.to_string()).await;
        }
        alice.sync().await;
        alice
    }

    /// In how many places something is missing.
    async fn gaps(&self) -> usize {
        let messages = self.messages().await;
        messages.iter().filter(|message| message.marks().gap.is_some()).count()
    }

    pub(super) async fn fills(&self, gap: &MessageId) {
        self.channels.fill_gap(&self.room, gap).await.unwrap();
    }

    async fn asks_for_older(&self) {
        self.channels.fetch_older(&self.room).await.unwrap();
    }

    /// The events that each request for what was missing went over.
    fn asked(&self, community: &Community) -> Vec<Vec<EventId>> {
        community.server.pages_of(&self.room, &self.me).unwrap()
    }
}

const LATEST: [&str; 10] = ["6", "7", "8", "9", "10", "11", "12", "13", "14", "15"];

#[tokio::test]
async fn what_a_sync_leaves_out_is_missing_in_its_place() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = Phone::away(&community, &bob).await;
    let shown = [&["…", "0", "…"], &LATEST[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 11, None));

    let gap = alice.gap_after("0").await;
    alice.fills(&gap).await;
    let shown = [&["…", "0", "1", "2", "3", "4", "5"], &LATEST[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 16, None));
    // It is not there any more, as the server said with its second answer.
    alice.fills(&gap).await;
    let sizes: Vec<_> = alice.asked(&community).iter().map(Vec::len).collect();
    assert_eq!(sizes, [5, 0]);
    let times = alice.messages().await;
    assert!(times.is_sorted_by(|one, other| one.timestamp < other.timestamp));
    // Every one is where it was sent.
    assert!(times.iter().skip(1).all(|message| message.marks().sent_at.is_none()));
}

/// Thousands of members can come and go without a word.
#[tokio::test]
async fn more_is_asked_for_as_long_as_there_is_nothing_to_see() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    bob.says("one").await;
    for _ in 0..360 {
        community.let_in("carol");
    }
    community.let_in("alice");
    let alice = community.phone("alice").await;
    alice.sync().await;
    alice.asks_for_older().await;
    assert_eq!(alice.stands().await, stand(&["one"], 0, Some(Start::Beginning)));
    let sizes: Vec<_> = alice.asked(&community).iter().map(Vec::len).collect();
    assert_eq!(sizes[..2], [100, 200]);
    assert_eq!(sizes.len(), 3);
}

#[tokio::test]
async fn a_request_ends_with_the_first_that_there_is_to_see() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    community.let_in("alice");
    let mut said = Vec::new();
    for body in 1..=230 {
        said.push(bob.says(&body.to_string()).await);
    }
    let alice = community.phone("alice").await;
    alice.sync().await;
    for (first, start) in [(131, None), (31, None), (1, Some(Start::Beginning))] {
        alice.asks_for_older().await;
        let all: Vec<_> = (first..=230).map(|body: usize| body.to_string()).collect();
        let edge = start.is_none().then(|| "…".to_owned());
        let shown: Vec<_> = edge.into_iter().chain(all).collect();
        assert_eq!(alice.stands().await, (shown, 0, start));
    }
    assert_eq!(alice.asked(&community).len(), 3);
}

/// Fewer messages than were asked for need not be the last ones.
#[tokio::test]
async fn deleted_messages_say_nothing_about_the_others() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    community.let_in("alice");
    for body in 1..=230 {
        let event = bob.says(&body.to_string()).await;
        if body == 200 {
            bob.matrix.redact(&community.room, &event).await.unwrap();
        }
    }
    let alice = community.phone("alice").await;
    alice.sync().await;
    alice.asks_for_older().await;
    let (shown, ..) = alice.stands().await;
    assert_eq!((shown.len(), &shown[0][..], &shown[1][..]), (199, "…", "32"));
    assert_eq!(alice.asked(&community).len(), 2);
}

/// What nobody can see leaves no line in the timeline.
#[tokio::test]
async fn two_gaps_with_nothing_between_them_are_one() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = community.member("alice").await;
    bob.says("one").await;
    alice.sync().await;
    bob.says("two").await;
    for _ in 0..12 {
        community.let_in("carol");
    }
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "one", "…"], 1, None));
    let gap = alice.gap_after("one").await;
    bob.says("three").await;
    for _ in 0..12 {
        community.let_in("carol");
    }
    bob.says("four").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "one", "…", "four"], 2, None));
    assert_eq!(alice.news().await, ["one", "four"]);
    // It is the same one.
    assert_eq!(alice.gap_after("one").await, gap);
    alice.fills(&gap).await;
    let shown = stand(&["…", "one", "two", "three", "four"], 4, None);
    assert_eq!(alice.stands().await, shown);
}

#[tokio::test]
async fn nothing_is_asked_for_that_the_server_has_deleted() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    for body in ["old 1", "old 2", "old 3"] {
        bob.says(body).await;
    }
    alice.sync().await;
    community.clock.advance(20 * DAY);
    for body in ["gone 1", "gone 2", "gone 3"] {
        bob.says(body).await;
    }
    community.clock.advance(100 * DAY);
    let mut kept = Vec::new();
    for body in 1..=12 {
        kept.push(bob.says(&format!("new {body}")).await);
    }
    alice.sync().await;
    // Whatever a server still shows is on its way out.
    let gap = alice.gap_after("old 3").await;
    alice.fills(&gap).await;
    let (shown, ..) = alice.stands().await;
    assert_eq!(shown[..7], ["…", "old 1", "old 2", "old 3", "new 1", "new 2", "new 3"]);
    assert_eq!(shown.len(), 16);
    let asked = alice.asked(&community);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].last(), Some(&kept[1]));

    // Those before the old ones are older still.
    alice.asks_for_older().await;
    let (shown, _, start) = alice.stands().await;
    assert_eq!((&shown[0][..], start), ("old 1", Some(Start::Deleted)));
    assert_eq!(alice.asked(&community).len(), 1);
}

#[tokio::test]
async fn a_community_says_how_long_its_messages_are_kept() {
    let (week, year) = (7 * DAY, 365 * DAY);
    let keeps =
        |time: Duration| StateEvent::new("m.room.retention", json!({ "max_lifetime": time.as_millis() as u64 }));
    for (kind, state, age, is_there) in [
        ("chat", Vec::new(), 80, true),
        ("chat", vec![keeps(week)], 80, false),
        ("chat", vec![keeps(year)], 100, true),
        // The most that the server allows.
        ("chat", vec![keeps(2 * year)], 366, false),
        ("announcement", Vec::new(), 1000, true),
        ("files", vec![keeps(week)], 1000, true),
    ] {
        let community = Community::with(false, kind, state).await;
        let bob = community.member("bob").await;
        community.let_in("alice");
        bob.says("before").await;
        for body in 1..=100 {
            bob.says(&body.to_string()).await;
        }
        community.clock.advance(age * DAY);
        let alice = community.phone("alice").await;
        alice.sync().await;
        let first = alice.channels.fetch_older(&community.room).await;
        first.unwrap();
        let (shown, _, start) = alice.stands().await;
        let asked = alice.asked(&community).len();
        match is_there {
            true => assert_eq!((shown.len(), start, asked), (101, None, 1), "{kind}, {age}"),
            false => assert_eq!(
                (shown.len(), start, asked),
                (0, Some(Start::Deleted), 1),
                "{kind}, {age}"
            ),
        }
    }
}

#[tokio::test]
async fn nothing_is_asked_for_from_before_the_account_came() {
    let hidden = StateEvent::new("m.room.history_visibility", json!({ "history_visibility": "joined" }));
    let community = Community::with(false, "chat", vec![hidden]).await;
    let bob = community.member("bob").await;
    for body in 1..=200 {
        bob.says(&format!("before {body}")).await;
    }
    community.let_in("alice");
    let first = bob.says("1").await;
    for body in 2..=150 {
        bob.says(&body.to_string()).await;
    }
    let alice = community.phone("alice").await;
    alice.sync().await;
    alice.asks_for_older().await;
    assert_eq!(alice.stands().await.2, None);
    for _ in 0..2 {
        alice.asks_for_older().await;
        let (shown, unread, start) = alice.stands().await;
        assert_eq!((shown.len(), unread), (150, 0));
        assert_eq!(start, Some(Start::Joined(SinceJoinedReason::HistoryOff)));
    }
    // The last request went over the first message that is for her.
    let asked = alice.asked(&community);
    assert_eq!(asked.len(), 2);
    assert!(asked[1].contains(&first));
}

/// The gap goes back to where the phone had been before, which does not say
/// why there is nothing before that.
#[tokio::test]
async fn it_stays_known_why_there_is_nothing_older() {
    let hidden = StateEvent::new("m.room.history_visibility", json!({ "history_visibility": "joined" }));
    let community = Community::with(false, "chat", vec![hidden]).await;
    let bob = community.member("bob").await;
    bob.says("before").await;
    let alice = community.member("alice").await;
    for body in 1..=15 {
        bob.says(&body.to_string()).await;
    }
    alice.sync().await;
    assert_eq!(alice.stands().await.2, None);
    alice.asks_for_older().await;
    let (shown, _, start) = alice.stands().await;
    assert_eq!((shown.len(), &shown[0][..]), (15, "1"));
    assert_eq!(start, Some(Start::Joined(SinceJoinedReason::HistoryOff)));
}

#[tokio::test]
async fn a_gap_that_the_server_does_not_know_any_more_stays_between_others() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = Phone::away(&community, &bob).await;
    community.server.refuse_gaps();
    let gap = alice.gap_after("0").await;
    let refused = alice.channels.fill_gap(&community.room, &gap).await.unwrap_err();
    assert_eq!(refused.code, codes::GAP_REFUSED);
    // There is no more to find out about what was before everything else.
    alice.asks_for_older().await;
    let shown = [&["0", "…"], &LATEST[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 11, Some(Start::Deleted)));

    // Of a room that is no channel there is nothing to fetch.
    let elsewhere = RoomId::new("!elsewhere");
    alice.channels.fetch_older(&elsewhere).await.unwrap();
    alice.channels.fill_gap(&elsewhere, &gap).await.unwrap();
}

#[tokio::test]
async fn a_message_can_be_looked_up_and_gone_to() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    community.let_in("alice");
    let (one, two) = (bob.says("one").await, bob.says("two").await);
    let oops = bob.says("oops").await;
    bob.matrix.redact(&community.room, &oops).await.unwrap();
    for body in 1..=250 {
        bob.says(&body.to_string()).await;
    }
    let alice = community.phone("alice").await;
    alice.sync().await;
    let (channels, room) = (&alice.channels, &community.room);

    // Whoever quotes it does not go there.
    let quoted = channels.message(room, &two).await.unwrap().unwrap();
    assert_eq!((in_words(&quoted), quoted.sender), ("two".to_owned(), bob.me.clone()));
    assert_eq!(alice.stands().await, stand(&["…"], 0, None));
    let nowhere = EventId::new("$nowhere");
    assert_eq!(channels.message(room, &nowhere).await.unwrap(), None);
    // The server says that somebody deleted it.
    assert_eq!(channels.message(room, &oops).await.unwrap(), None);
    assert_eq!(channels.fetch(room, &oops).await.unwrap(), None);
    assert_eq!(alice.stands().await, stand(&["…"], 0, None));

    let there = channels.fetch(room, &two).await.unwrap().unwrap();
    assert_eq!(there.id, MessageId::of_event(&two));
    let (shown, unread, start) = alice.stands().await;
    assert_eq!((shown.len(), &shown[1][..], unread), (252, "two", 0));
    assert_eq!(start, Some(Start::Beginning));
    let asked = alice.asked(&community).len();
    assert!(channels.fetch(room, &one).await.unwrap().is_some());
    assert!(channels.message(room, &one).await.unwrap().is_some());
    // Nothing is missing any more where it could be.
    assert_eq!(channels.fetch(room, &nowhere).await.unwrap(), None);
    assert_eq!(alice.asked(&community).len(), asked);
}

/// Its server gets it from the others once somebody asks for what is missing.
#[tokio::test]
async fn a_message_that_the_server_does_not_have_yet_can_be_gone_to() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    community.server.cut_off(&community.room, &[&bob.me]).unwrap();
    let there = bob.says("there").await;
    bob.says("back").await;
    community.server.reconnect(&community.room, 1).unwrap();
    for body in 1..=30 {
        bob.says(&body.to_string()).await;
        if body % 15 == 0 {
            alice.sync().await;
        }
    }
    let (channels, room) = (&alice.channels, &community.room);
    let (shown, ..) = alice.stands().await;
    assert_eq!((alice.gaps().await, shown.len()), (3, 24));
    assert_eq!(channels.message(room, &there).await.unwrap(), None);
    assert!(alice.asked(&community).is_empty());

    // From the latest on, until it is there.
    let found = channels.fetch(room, &there).await.unwrap().unwrap();
    assert_eq!(found.id, MessageId::of_event(&there));
    let (shown, ..) = alice.stands().await;
    assert_eq!(shown[..6], ["…", "one", "…", "there", "back", "1"]);
    assert_eq!(shown.len(), 35);
}

#[tokio::test]
async fn one_page_is_asked_for_at_a_time() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = Phone::away(&community, &bob).await;
    let (channels, room) = (&alice.channels, &community.room);
    let messages = alice.messages().await;
    let gaps = messages.iter().filter(|message| message.marks().gap.is_some());
    let gaps: Vec<_> = gaps.map(|gap| gap.id.clone()).collect();
    let fills = |gap: usize| channels.fill_gap(room, &gaps[gap]);
    alice.archive.take_turns();
    let (one, two, three, four) = futures::join!(fills(1), fills(1), fills(0), fills(1));
    for result in [one, two, three, four] {
        result.unwrap();
    }
    let sizes: Vec<_> = alice.asked(&community).iter().map(Vec::len).collect();
    // Whoever had waited found that something had come.
    assert_eq!(sizes, [5, 3, 0]);
    let (shown, _, start) = alice.stands().await;
    assert_eq!((shown.len(), start), (16, Some(Start::Beginning)));
}

impl Community {
    /// Something is missing on the phone in seven places, a message among it
    /// from another time: once from the future, once from the past.
    async fn has_gaps(&self) -> (Phone, Vec<EventId>) {
        let (alice, bob) = (self.member("alice").await, self.member("bob").await);
        let clock = &self.clock;
        let mut odd = Vec::new();
        for part in 1..=7 {
            clock.advance(60 * 60 * SECOND);
            for body in 1..=12 {
                bob.says(&format!("{part}.{body}")).await;
                if body == 1 {
                    let now = clock.now();
                    clock.set(if part % 2 == 0 { now - DAY } else { now + DAY });
                    odd.push(bob.says(&format!("odd {part}")).await);
                    clock.set(now);
                }
            }
            alice.sync().await;
        }
        assert_eq!(alice.gaps().await, 7);
        (alice, odd)
    }
}

/// Any server can say any time.
#[tokio::test]
async fn a_message_can_be_gone_to_wherever_it_is_missing() {
    let community = Community::new(false).await;
    let (alice, odd) = community.has_gaps().await;
    // Each gap takes two requests, of which the second says that this was all;
    // but for the first gap, where the channel begins.
    for (part, gaps, asked) in [(7, 7, 1), (4, 4, 7), (6, 2, 11), (5, 2, 11)] {
        let found = alice.channels.fetch(&community.room, &odd[part - 1]).await.unwrap();
        assert_eq!(in_words(&found.unwrap()), format!("odd {part}"));
        assert_eq!((alice.gaps().await, alice.asked(&community).len()), (gaps, asked));
    }
}

/// It does not go on for ever for one of which nobody knows.
#[tokio::test]
async fn a_message_that_is_nowhere_is_not_looked_for_everywhere() {
    let community = Community::new(false).await;
    let (alice, _) = community.has_gaps().await;
    let nowhere = EventId::new("$nowhere");
    for (gaps, asked) in [(2, 10), (0, 13), (0, 13)] {
        assert_eq!(alice.channels.fetch(&community.room, &nowhere).await.unwrap(), None);
        assert_eq!((alice.gaps().await, alice.asked(&community).len()), (gaps, asked));
    }
}

#[tokio::test]
async fn a_message_is_not_there_when_the_server_does_not_take_the_gap() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = Phone::away(&community, &bob).await;
    let there = alice
        .matrix
        .fill_gap(&community.room, &TimelineGap::whole_timeline(), 100)
        .await;
    let three = there
        .unwrap()
        .events
        .into_iter()
        .find(|event| event.content["body"] == "3")
        .unwrap();
    community.server.refuse_gaps();
    for event in [&three.event_id, &EventId::new("$nowhere")] {
        let found = alice.channels.fetch(&community.room, event).await;
        assert_eq!(found.unwrap(), None);
    }
    let shown = [&["0", "…"], &LATEST[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 11, Some(Start::Deleted)));
}

/// Whoever logs in once more asks a server that says all from the beginning.
#[tokio::test]
async fn another_login_gets_what_the_one_before_could_not() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    bob.says("before").await;
    let alice = Phone::away(&community, &bob).await;
    community.server.refuse_gaps();
    alice.asks_for_older().await;
    let shown = [&["0", "…"], &LATEST[..]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 11, Some(Start::Deleted)));

    let alice = community.log_in_again(alice).await;
    bob.says("16").await;
    alice.sync().await;
    alice.fills(&alice.gap_after("15").await).await;
    let shown = ["before", "0", "1", "2", "3", "4", "5"];
    let shown = [&shown[..], &LATEST[..], &["16"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 17, Some(Start::Beginning)));
}

/// Nobody gives it the key to what was said before it, also on the same phone.
#[tokio::test]
async fn another_login_is_there_only_from_then_on() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    alice.sync().await;
    let first = alice.channels.there_since(&community.room).await.unwrap();
    community.clock.advance(60 * SECOND);
    bob.says("before").await;
    alice.sync().await;
    assert_eq!(alice.channels.there_since(&community.room).await.unwrap(), first);

    let alice = community.log_in_again(alice).await;
    assert_eq!(alice.channels.there_since(&community.room).await.unwrap(), None);
    alice.sync().await;
    let now = alice.channels.there_since(&community.room).await.unwrap();
    assert!(now >= first.map(|first| first.saturating_add(Duration::from_mins(1))));
}

/// The rule can change later, which does not say anything about what was there
/// before the account came.
#[tokio::test]
async fn another_login_does_not_get_what_is_not_for_the_account() {
    let visibility = |who| StateEvent::new("m.room.history_visibility", json!({ "history_visibility": who }));
    for changes in [true, false] {
        let community = Community::with(false, "chat", vec![visibility("joined")]).await;
        let bob = community.member("bob").await;
        bob.says("before").await;
        let alice = Phone::away(&community, &bob).await;
        let start = Some(Start::Joined(SinceJoinedReason::HistoryOff));
        let shown = [&["0", "…"], &LATEST[..]].concat();
        assert_eq!(alice.stands().await, stand(&shown, 11, start));

        if changes {
            let shared = community.service.send_state(&community.room, visibility("shared"));
            shared.await.unwrap();
        }
        let alice = community.log_in_again(alice).await;
        bob.says("16").await;
        alice.sync().await;
        alice.fills(&alice.gap_after("15").await).await;
        let shown = [&["0", "1", "2", "3", "4", "5"], &LATEST[..], &["16"]].concat();
        assert_eq!(alice.stands().await, stand(&shown, 17, start), "{changes}");
    }
}

/// The first message after a gap says where the others go, also when it has
/// just been deleted.
#[tokio::test]
async fn what_is_deleted_still_says_where_others_are_missing() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("0").await;
    alice.sync().await;
    community.clock.advance(60 * SECOND);
    let mut said = Vec::new();
    for body in 1..=150 {
        said.push(bob.says(&body.to_string()).await);
    }
    alice.sync().await;
    bob.matrix.redact(&community.room, &said[140]).await.unwrap();

    // The page is too short to have what the phone has from before the gap.
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    alice.fills(&alice.gap_after("150").await).await;
    let missing = (1..=140).map(|body| body.to_string());
    let latest = (142..=150).map(|body: usize| body.to_string());
    let shown: Vec<_> = missing.chain(["recalled by Sender".to_owned()]).chain(latest).collect();
    let (now, _, start) = alice.stands().await;
    assert_eq!((&now[..3], start), (&["…", "0", "…"].map(str::to_owned)[..], None));
    assert!(now.len() > 90 && shown.ends_with(&now[3..]), "{now:?}");
}

/// The app ended before it had noted how far it was. The server says all once
/// more, and has more by now.
#[tokio::test]
async fn a_sync_can_come_again_with_more() {
    for is_from_the_future in [false, true] {
        let community = Community::new(false).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let clock = &community.clock;
        let now = clock.now();
        if is_from_the_future {
            // Those that come after it have no room between them.
            clock.set(now + DAY);
        }
        bob.says("0").await;
        clock.set(now + SECOND);
        alice.sync().await;
        for body in 1..=15 {
            bob.says(&body.to_string()).await;
        }
        let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        alice.hear(&items).await;
        let shown = [&["…", "0", "…"], &LATEST[..]].concat();
        assert_eq!(alice.stands().await, stand(&shown, 11, None));

        for body in 16..=19 {
            bob.says(&body.to_string()).await;
        }
        let alice = community.reopen(alice).await;
        alice.sync().await;
        // It begins with "10", and nothing is missing before that.
        let latest = [&LATEST[..], &["16", "17", "18", "19"]].concat();
        let shown = [&["…", "0", "…"], &latest[..]].concat();
        assert_eq!(alice.stands().await, stand(&shown, 15, None));

        alice.fills(&alice.gap_after("0").await).await;
        let shown = [&["…", "0", "1", "2", "3", "4", "5"], &latest[..]].concat();
        assert_eq!(alice.stands().await, stand(&shown, 20, None));
    }
}

/// A sync can say meanwhile that more is missing there. Then the page that was
/// on its way does not have all of it.
#[tokio::test]
async fn a_gap_can_change_while_a_page_is_on_its_way() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("one").await;
    alice.sync().await;
    let goes_on = async |body| {
        bob.says(body).await;
        for _ in 0..12 {
            community.let_in("carol");
        }
        alice.matrix.sync_once(Duration::ZERO).await.unwrap()
    };
    alice.hear(&goes_on("two").await).await;
    let gap = alice.gap_after("one").await;
    let news = goes_on("three").await;

    // Both wait for whoever writes now, the sync first.
    let writing = alice.channels.inner.writing.lock().await;
    let lets_go = async {
        tokio::task::yield_now().await;
        drop(writing);
    };
    futures::join!(alice.hear(&news), alice.fills(&gap), lets_go);
    let shown = ["…", "one", "…"];
    assert_eq!(alice.stands().await, stand(&shown, 1, None));
    assert_eq!(alice.asked(&community).len(), 1);
    alice.fills(&alice.gap_after("one").await).await;
    let shown = ["…", "one", "two", "three"];
    assert_eq!(alice.stands().await, stand(&shown, 3, None));
}

/// What the phone has never had is before everything else, however much that
/// is by now.
#[tokio::test]
async fn the_beginning_is_never_too_far_back() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let now = community.clock.now();
    // Whoever goes by its time looks among the latest.
    community.clock.set(now + 365 * DAY);
    let there = bob.says("there").await;
    community.clock.set(now);
    community.let_in("alice");
    let alice = community.phone("alice").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…"], 0, None));
    let others = (0..5_001).map(|n| {
        Mutation::InsertMessage(MessageRecord {
            conversation: alice.conversation(),
            id: MessageId::new(format!("$other{n}")),
            sender: bob.me.clone(),
            timestamp: community.clock.now() + SECOND * n,
            event_id: Some(EventId::new(format!("$other{n}"))),
            content: text("other"),
        })
    });
    alice.archive.commit(others.collect()).await.unwrap();
    let found = alice.channels.fetch(&community.room, &there).await.unwrap();
    assert_eq!(in_words(&found.unwrap()), "there");
}

/// However many others there are between the two.
#[tokio::test]
async fn a_page_goes_over_everything_up_to_the_next_gap() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = Phone::away(&community, &bob).await;
    for body in 16..=600 {
        bob.says(&body.to_string()).await;
        if body % 10 == 0 {
            alice.sync().await;
        }
    }
    assert_eq!(alice.gaps().await, 2);
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    alice.fills_page(&alice.gap_after("600").await, 1000).await;
    let shown = (0..=600).map(|body| body.to_string()).collect();
    assert_eq!(alice.stands().await, (shown, 601, Some(Start::Beginning)));
}

/// One that never went stands between two gaps, and does not say what is
/// missing at which.
#[tokio::test]
async fn what_never_went_says_nothing_about_the_others() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    bob.says("before").await;
    let alice = community.member("alice").await;
    let goes_on = async |body| {
        bob.says(body).await;
        for _ in 0..12 {
            community.let_in("carol");
        }
    };
    bob.says("one").await;
    alice.sync().await;
    goes_on("two").await;
    alice.sync().await;
    community.server.refuse_messages(Some(forbidden()));
    alice.writes("lost").await;
    alice.sends_out().await;
    community.server.refuse_messages(None);
    let shown = ["…", "one", "…", "lost"];
    assert_eq!(alice.stands().await, stand(&shown, 0, None));

    goes_on("three").await;
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    let shown = [&shown[..], &["…"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 0, None));
    alice.fills(&alice.gap_after("lost").await).await;
    let shown = ["before", "one", "lost", "two", "three"];
    assert_eq!(alice.stands().await, stand(&shown, 2, Some(Start::Beginning)));
}

/// The first sync of a login brings the latest of the room in its order. Where
/// the phone has the first of them, it has those before that as well.
#[tokio::test]
async fn nothing_is_missing_before_what_another_login_had() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    for body in ["1", "2", "3"] {
        bob.says(body).await;
    }
    alice.sync().await;
    let alice = community.log_in_again(alice).await;
    alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    bob.says("4").await;
    let mut latest = community.server.everything_in(&community.room, &alice.matrix).unwrap();
    latest.retain(|event| event.content["body"].as_str().is_some_and(|body| body >= "2"));
    alice
        .hears(TimelineGap::whole_timeline(), &latest.iter().collect::<Vec<_>>())
        .await;
    assert_eq!(alice.stands().await, stand(&["…", "1", "2", "3", "4"], 4, None));
}

/// The first sync of a login has all of a small room.
#[tokio::test]
async fn a_first_sync_can_have_everything() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    bob.says("before").await;
    let alice = community.member("alice").await;
    bob.says("one").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "one"], 1, None));
    let alice = community.log_in_again(alice).await;
    alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    bob.says("two").await;
    let all = community.server.everything_in(&community.room, &alice.matrix).unwrap();
    alice.hear_of(&all.iter().collect::<Vec<_>>()).await;
    let shown = stand(&["before", "one", "two"], 2, Some(Start::Beginning));
    assert_eq!(alice.stands().await, shown);
}

/// Only what the server had says that the phone had everything before it.
#[tokio::test]
async fn what_is_not_from_the_server_does_not_say_what_the_phone_had() {
    for (what, shown) in [
        ("a line", ["Removed: carol", "before", "0", "1"]),
        ("an own message", ["before", "0", "own", "1"]),
        ("an old backup", ["old", "before", "0", "1"]),
    ] {
        let community = Community::new(false).await;
        let bob = community.member("bob").await;
        bob.says("before").await;
        let alice = community.member("alice").await;
        community.server.refuse_gaps();
        alice.asks_for_older().await;
        assert_eq!(alice.stands().await, stand(&[], 0, Some(Start::Deleted)));

        match what {
            "a line" => {
                let removed = community.done("carol", MemberChange::Removed);
                alice.notes(&[removed]).await;
                bob.says("0").await;
                alice.sync().await;
            }
            "an own message" => {
                bob.says("0").await;
                let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
                alice.writes("own").await;
                alice.sends_out().await;
                // It is not sure any more that it is behind what comes.
                community.clock.advance(90 * SECOND);
                alice.hear(&items).await;
            }
            _ => {
                let old = alice.in_old_backup(&EventId::new("$old"), &bob, "old");
                alice.restores([old]).await;
                bob.says("0").await;
                alice.sync().await;
            }
        }
        let (here, ..) = alice.stands().await;
        assert_eq!((here.len(), &here[1][..]), (2, "0"), "{here:?}");

        let alice = community.log_in_again(alice).await;
        bob.says("1").await;
        alice.sync().await;
        alice.fills(&alice.gaps_here().await.pop().unwrap()).await;
        let (now, _, start) = alice.stands().await;
        assert_eq!(
            (&now[..], start),
            (&shown.map(str::to_owned)[..], Some(Start::Beginning))
        );
    }
}

/// Another version of what the server has, or some of it.
#[tokio::test]
async fn something_can_be_missing_before_what_an_old_backup_has() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    community.let_in("alice");
    for body in ["one", "two"] {
        bob.says(body).await;
    }
    let three = bob.says("three").await;
    let alice = community.phone("alice").await;
    alice.restores([alice.in_old_backup(&three, &bob, "forged")]).await;
    alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    bob.says("four").await;
    let mut latest = community.server.everything_in(&community.room, &alice.matrix).unwrap();
    let latest = latest.split_off(latest.len() - 2);
    alice
        .hears(TimelineGap::whole_timeline(), &latest.iter().collect::<Vec<_>>())
        .await;
    let (shown, _, start) = alice.stands().await;
    assert_eq!(
        (&shown[..], start),
        (&["…", "three", "four"].map(str::to_owned)[..], None)
    );
    alice.fills_all().await;
    let (shown, _, start) = alice.stands().await;
    assert_eq!(shown, ["one", "two", "three", "four"]);
    assert_eq!(start, Some(Start::Beginning));
    assert!(!alice.messages().await.iter().any(MessageRecord::is_from_old_backup));
}

/// As above, for whoever looks back.
#[tokio::test]
async fn what_an_old_backup_has_does_not_end_a_gap() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    community.let_in("alice");
    bob.says("one").await;
    let two = bob.says("two").await;
    bob.says("three").await;
    let alice = community.phone("alice").await;
    alice.restores([alice.in_old_backup(&two, &bob, "forged")]).await;
    alice.sync().await;
    alice.fills_page(&alice.gaps_here().await.pop().unwrap(), 2).await;
    let (shown, ..) = alice.stands().await;
    assert_eq!(shown, ["…", "two", "three"]);
    alice.fills_all().await;
    let (shown, ..) = alice.stands().await;
    assert_eq!(shown, ["one", "two", "three"]);
}

/// The app ended before it had noted how far it was, and somebody has deleted
/// the last message since.
#[tokio::test]
async fn a_sync_can_come_again_without_its_last_message() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("0").await;
    alice.sync().await;
    let mut said = Vec::new();
    for body in 1..=15 {
        said.push(bob.says(&body.to_string()).await);
    }
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    alice.hear(&items).await;
    bob.matrix.redact(&community.room, &said[14]).await.unwrap();
    let alice = community.reopen(alice).await;
    alice.sync().await;
    // It begins with another one, for it says that one was deleted.
    let shown = [&["…", "0", "…"], &LATEST[..9], &["recalled by Sender"]].concat();
    assert_eq!(alice.stands().await, stand(&shown, 10, None));
}

/// What is missing at each of them is still before what comes now.
#[tokio::test]
async fn gaps_make_room_and_keep_their_order() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.clock.advance(60 * SECOND);
    bob.says("one").await;
    alice.sync().await;
    let (inner, room) = (&alice.channels.inner, &community.room);
    let one = alice.messages().await.pop().unwrap();
    let before = |millis: i64| Timestamp::from_millis(one.timestamp.as_millis() - millis);
    let mut work = Work::on(inner, room, None).await.unwrap();
    for n in 1..=3 {
        let (id, gap) = (MessageId::new(format!("!gap {n}")), TimelineGap::new(n.to_string()));
        work.put_gap(id, &gap, before(4 - n));
    }
    work.finish().await.unwrap();
    let gaps = alice.gaps_here().await;
    assert_eq!(gaps.len(), 4);

    let mut work = Work::on(inner, room, None).await.unwrap();
    let entries = [30_000, 20_000, 10_000].map(|millis| Entry {
        time: before(millis),
        known: None,
        is_gap: false,
    });
    let places = work.lay_out(&entries, Where::Before(one.timestamp, &one.id)).await;
    assert_eq!(places.unwrap(), entries.map(|entry| entry.time));
    work.finish().await.unwrap();
    assert_eq!(alice.gaps_here().await, gaps);
    let messages = alice.messages().await;
    assert!(messages[3].timestamp < before(30_000));
}

/// The oldest of a page are on their way out, and the page fills another gap
/// all the same.
#[tokio::test]
async fn what_is_too_old_does_not_count_for_the_next_gap() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    for body in 1..=15 {
        bob.says(&format!("old {body}")).await;
    }
    community.clock.advance((KEPT + 1) * DAY);
    let alice = Phone::away(&community, &bob).await;
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    alice.fills_page(&alice.gap_after("15").await, 1000).await;
    let shown = (0..=15).map(|body| body.to_string()).collect();
    assert_eq!(alice.stands().await, (shown, 16, Some(Start::Deleted)));
}

impl Phone {
    /// Moves `gap` to the time of the one behind it, as when there was no room
    /// between that and the one before.
    async fn has_no_room_for(&self, gap: &MessageId) {
        let messages = self.messages().await;
        let at = messages.iter().position(|message| message.id == *gap).unwrap();
        let mut moved = messages[at].clone();
        moved.timestamp = messages[at + 1].timestamp;
        self.archive.commit(vec![Mutation::PutMessage(moved)]).await.unwrap();
    }
}

/// A page can bring what is behind the gap as well. That stays there and says
/// nothing about what is ahead, also where the first has the time of the gap.
#[tokio::test]
async fn what_is_behind_a_gap_stays_there() {
    for has_room in [true, false] {
        let community = Community::new(false).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        bob.says("0").await;
        alice.sync().await;
        let alice = community.log_in_again(alice).await;
        alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        for body in ["1", "2", "3", "4"] {
            bob.says(body).await;
        }
        let mut latest = community.server.everything_in(&community.room, &alice.matrix).unwrap();
        let latest = latest.split_off(latest.len() - 2);
        alice
            .hears(TimelineGap::whole_timeline(), &latest.iter().collect::<Vec<_>>())
            .await;
        let gap = alice.gap_after("0").await;
        if !has_room {
            alice.has_no_room_for(&gap).await;
        }
        alice.fills_page(&gap, 3).await;
        let (shown, ..) = alice.stands().await;
        assert_eq!(shown, ["…", "0", "…", "2", "3", "4"], "{has_room}");
    }
}

/// What came late to this phone is not for the gap that is ahead of it.
#[tokio::test]
async fn what_is_behind_such_a_message_is_not_for_its_gap() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let alice = Phone::away(&community, &bob).await;
    alice.has_no_room_for(&alice.gap_after("0").await).await;
    let messages = alice.messages().await;
    let seven = messages.iter().find(|message| in_words(message) == "7").unwrap();
    let without = Mutation::DeleteMessage {
        conversation: alice.conversation(),
        id: seven.id.clone(),
    };
    alice.archive.commit(vec![without]).await.unwrap();
    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    alice.fills_page(&alice.gap_after("15").await, 1000).await;
    let (shown, ..) = alice.stands().await;
    let others = (0..=15).filter(|body| *body != 7);
    let expected: Vec<_> = others.chain([7]).map(|body| body.to_string()).collect();
    assert_eq!(shown, expected);
}

/// The app ended before it had noted how far it was, and the user had read
/// everything by then.
#[tokio::test]
async fn what_comes_again_stays_read() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let mut said = Vec::new();
    for body in ["1", "2", "3"] {
        said.push(bob.says(body).await);
    }
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    alice.hear(&items).await;
    alice.marks_read(&said[2]).await;
    assert_eq!(alice.stands().await, stand(&["…", "1", "2", "3"], 0, None));
    let alice = community.reopen(alice).await;
    bob.says("4").await;
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "1", "2", "3", "4"], 1, None));
}

/// Of what two syncs have brought, one that came late stands behind the first,
/// and what is missing is ahead of that.
#[tokio::test]
async fn two_syncs_can_come_again_as_one() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("0").await;
    alice.sync().await;
    let mut gaps = Vec::new();
    for _ in 0..2 {
        for _ in 1..=12 {
            bob.says("not heard yet").await;
        }
        let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        gaps.extend(items.into_iter().filter_map(|item| match item {
            SyncItem::Gap { gap, .. } => Some(gap),
            _ => None,
        }));
    }
    for body in ["late", "one", "two"] {
        bob.says(body).await;
    }
    let mut everything = community.server.everything_in(&community.room, &alice.matrix).unwrap();
    let latest = everything.split_off(everything.len() - 3);
    let ([late, one, two], [before, now]) = (&latest[..], &gaps[..]) else {
        panic!("{latest:?}, {gaps:?}");
    };
    alice.hears(before.clone(), &[one]).await;
    alice.hear_of(&[late, two]).await;
    let shown = stand(&["…", "0", "…", "one", "late", "two"], 4, None);
    assert_eq!(alice.stands().await, shown);
    alice.hears(now.clone(), &[late, one, two]).await;
    assert_eq!(alice.stands().await, shown);
}

/// A sync can bring a change of the channel and no event of its timeline. What
/// came before that is known all the same when it comes again.
#[tokio::test]
async fn what_came_before_another_sync_is_known_again() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("0").await;
    alice.sync().await;
    for body in 1..=15 {
        bob.says(&body.to_string()).await;
    }
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    alice.hear(&items).await;
    let there = alice.stands().await;
    assert_eq!(there.0[..4], ["…", "0", "…", "6"]);
    let topic = community.event("topic", "bob", "m.room.topic", json!({ "topic": "Tea" }));
    alice.hear(&[SyncItem::State(topic)]).await;
    alice.hear(&items).await;
    assert_eq!(alice.stands().await, there);
}

/// The app ended before it had noted how far it was, and the user had looked
/// at what was missing by then.
#[tokio::test]
async fn what_comes_again_is_not_missing_again() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("0").await;
    alice.sync().await;
    for body in 1..=15 {
        bob.says(&body.to_string()).await;
    }
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    alice.hear(&items).await;
    alice.fills_page(&alice.gap_after("0").await, 3).await;
    let there = alice.stands().await;
    assert_eq!(there.0[..4], ["…", "0", "…", "3"]);
    alice.hear(&items).await;
    assert_eq!(alice.stands().await, there);

    alice.fills(&alice.gap_after("0").await).await;
    let there = alice.stands().await;
    assert_eq!(there.0[..4], ["…", "0", "1", "2"]);
    alice.hear(&items).await;
    assert_eq!(alice.stands().await, there);
}
