// SPDX-License-Identifier: AGPL-3.0-only

//! The channels between two phones, from what one of them writes to what the
//! app shows on the other.

use usir_core::online::Connection;

use super::*;
use crate::api::app::NetworkKind;
use crate::api::chats::ChatState;
use crate::api::conversation::{ForwardTarget, WindowEdge, WindowEdges, WindowPlace};
use crate::api::reports::ReportReason;
use crate::conversation::{Chat, forward};
use crate::session::tests::chats::{by_id, request};

mod files;

/// Alice and Bob, who are both in a channel of her community.
struct Two {
    world: World,
    alice: App,
    bob: App,
    /// The channel on their phones.
    hers: Channel,
    his: Channel,
}

impl Two {
    async fn meet() -> Self {
        let world = World::new();
        let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
        let id = alice.creates("读书会").await;
        bob.joins(&alice, &id, "小波").await;
        let (hers, his) = (alice.channel(&id, "general").await, bob.channel(&id, "general").await);
        // What comes from now on is not from the moment in which he joined.
        world.clock.advance(Duration::from_secs(1));
        Self {
            world,
            alice,
            bob,
            hers,
            his,
        }
    }

    /// Alice sends a message, whose event this gives.
    async fn alice_sends(&self, content: Value) -> EventId {
        let matrix = self.alice.matrix();
        let sent = matrix.send_message(&self.hers.place.room, "m.room.message", content);
        sent.await.unwrap()
    }

    /// Alice writes these one after the other.
    async fn alice_writes(&self, messages: impl IntoIterator<Item = String>) -> Vec<EventId> {
        let mut events = Vec::new();
        for message in messages {
            events.push(self.alice_sends(text(&message)).await);
        }
        events
    }

    /// Alice's phone loses the server and the network, or finds them again.
    async fn alice_has_a_server(&self, has: bool) {
        self.world.server.set_reachable(has);
        self.alice.has_network(has).await;
    }

    /// Waits for `what` while the time goes on.
    async fn meanwhile<T>(&self, what: impl Future<Output = T>) -> T {
        self.world.meanwhile(Duration::from_secs(1), what).await
    }

    /// Bob asks Alice for a private chat, whose ID this gives.
    async fn bob_asks_for_a_chat(&self) -> String {
        for app in [&self.alice, &self.bob] {
            let online = &app.phone.core.online;
            let set_up = online.with(|modules| async move { modules.identity.set_up().await });
            set_up.await.unwrap();
        }
        let new = request(by_id(self.alice.user.as_str()), "Hello");
        self.bob.phone.chats().start_chat(new).await.unwrap()
    }

    /// The two have a private chat, whose ID this gives.
    async fn talk_in_private(&self) -> String {
        let id = self.bob_asks_for_a_chat().await;
        self.alice.phone.list().shows(|list| !list.is_empty()).await;
        let accepted = self.alice.phone.chats().accept_request(id.clone(), false).await;
        accepted.unwrap();
        let mut list = self.bob.phone.list();
        list.shows(|list| list[0].state == ChatState::Active).await;
        id
    }
}

impl App {
    /// The phone has a network again, or loses it.
    pub(super) async fn has_network(&self, has: bool) {
        let core = &self.phone.core;
        core.set_network(if has { NetworkKind::Wifi } else { NetworkKind::None });
        let mut connection = core.online.connection();
        let is_so = |now: &Connection| (*now == Connection::NoNetwork) != has;
        connection.wait_for(is_so).await.unwrap();
    }
}

/// What the items say; "…" for a gap.
fn in_words(items: &[TimelineItem]) -> Vec<String> {
    let words = items.iter().map(|item| match item {
        TimelineItem::Message { message } => match &message.content {
            MessageContent::Text { text, .. } => text.clone(),
            other => format!("{other:?}"),
        },
        TimelineItem::Gap { .. } => "…".to_owned(),
        TimelineItem::Note { .. } => unreachable!("channels have none"),
    });
    words.collect()
}

fn numbers(numbers: std::ops::RangeInclusive<u32>) -> Vec<String> {
    numbers.map(|number| number.to_string()).collect()
}

/// Whether an own message is so far.
fn is(state: SendState) -> impl Fn(&MessageView) -> bool {
    move |view| view.sending.as_ref() == Some(&state)
}

const WAITS: SendState = SendState::Waiting {
    reason: WaitReason::Network,
};

#[tokio::test]
async fn what_somebody_writes_shows_on_the_other_phone() {
    let two = Two::meet().await;
    let mut state = Screen::of(two.his.state());
    state.shows(|state| state.unread == 0).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;

    let hi = two.alice_sends(text("Hi")).await;
    let shown = to_him.shows(hi.as_str(), |_| true).await;
    assert_eq!(
        (shown.content, shown.outgoing, shown.sending),
        (says("Hi"), false, None)
    );
    assert_eq!(shown.unproven, None);
    let own = to_her.shows(hi.as_str(), |_| true).await;
    assert_eq!((own.outgoing, own.sending), (true, Some(SendState::Sent)));

    let mut to_bob = text("@小波");
    to_bob["m.mentions"] = json!({ "user_ids": [two.bob.user] });
    let to_bob = two.alice_sends(to_bob).await;
    to_him.shows(to_bob.as_str(), |view| view.mentions_me).await;
    let counts =
        |unread, mentions| move |state: &ConversationState| (state.unread, state.unread_mentions) == (unread, mentions);
    state.shows(counts(2, 1)).await;
    two.his.mark_read(hi.to_string()).await.unwrap();
    state.shows(counts(1, 1)).await;
    two.his.mark_read(to_bob.to_string()).await.unwrap();
    state.shows(counts(0, 0)).await;
    let refused = two.his.mark_read("nothing".to_owned()).await.unwrap_err();
    assert_eq!(refused.code, NOT_FOUND);
}

/// What is on the phone can be read without a login too.
#[tokio::test]
async fn what_waits_can_be_marked_as_read_when_the_login_is_over() {
    let two = Two::meet().await;
    let mut state = Screen::of(two.his.state());
    let hi = two.alice_sends(text("Hi")).await;
    let there = two.alice_sends(text("Are you there?")).await;
    state.shows(|state| state.unread == 2).await;
    two.bob.phone.auth.log_out(true).await.unwrap();
    let read_only = Some(NoSendReason::AccountReadOnly);
    state.shows(|state| state.no_send == read_only).await;
    for (seen, left) in [(&hi, 1), (&there, 0), (&hi, 0)] {
        two.his.mark_read(seen.to_string()).await.unwrap();
        state.shows(|state| state.unread == left).await;
    }
    let refused = two.his.mark_read("nothing".to_owned()).await.unwrap_err();
    assert_eq!(refused.code, NOT_FOUND);

    two.bob.phone.auth.log_out(false).await.unwrap();
    let refused = two.his.mark_read(hi.to_string()).await.unwrap_err();
    assert_eq!(refused.code, NO_SESSION);
}

/// From the moment on that the user has written it.
#[tokio::test]
async fn a_message_says_how_far_it_is() {
    use MessageAction::{Forward, Quote as Answer, Recall};
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    two.world.matrix.hold_answers_to_messages(true);
    let one = two.hers.send(write("one")).await.unwrap();
    to_him.items.shows(|items| in_words(items) == ["one"]).await;
    // Her phone waits for the answer, unless a sync says it sooner, and what is
    // behind it in the queue waits as well.
    let second = two.hers.send(write("two")).await.unwrap();
    let shown = to_her.shows(&second, |_| true).await;
    assert_eq!(
        (shown.content, shown.outgoing, shown.sending),
        (says("two"), true, Some(SendState::Sending))
    );
    assert_eq!(shown.actions, [Forward, Recall]);
    two.world.matrix.hold_answers_to_messages(false);
    // It can be answered as soon as the phone knows what to call it.
    let is_there = |view: &MessageView| is(SendState::Sent)(view) && view.actions == [Answer, Forward, Recall];
    for id in [&one, &second] {
        to_her.shows(id, is_there).await;
    }
    to_him.items.shows(|items| in_words(items) == ["one", "two"]).await;

    // An answer names the message as the others know it, and whom it is for.
    let to_all = Mention {
        start: 0,
        end: 4,
        target: MentionTarget::Everyone,
    };
    let answer = NewMessage {
        content: NewContent::Text {
            text: "@所有人 three".to_owned(),
            mentions: vec![to_all],
        },
        reply_to: Some(one.clone()),
    };
    let answer = two.hers.send(answer).await.unwrap();
    to_her.shows(&answer, is(SendState::Sent)).await;
    let items = to_him.items.shows(|items| items.len() == 3).await;
    let [
        TimelineItem::Message { message: one },
        _,
        TimelineItem::Message { message: three },
    ] = &items[..]
    else {
        panic!("{items:?}");
    };
    let quote = three.quote.as_ref().unwrap();
    assert_eq!(quote.message_id, one.message_id);
    assert_eq!(quote.quoted.as_ref().unwrap().text.as_deref(), Some("one"));
    let is_for_all = |mention: &Mention| mention.target == MentionTarget::Everyone;
    let names_all = matches!(&three.content, MessageContent::Text { mentions, .. } if mentions.iter().any(is_for_all));
    assert!(names_all && three.mentions_me, "{three:?}");
}

/// The user writes in the underground, and takes something back there.
#[tokio::test]
async fn what_is_written_without_a_network_goes_later() {
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    two.alice_has_a_server(false).await;
    let one = two.hers.send(write("one")).await.unwrap();
    let oh = two.hers.send(write("Oh")).await.unwrap();
    two.hers.send(write("two")).await.unwrap();
    for id in [&one, &oh] {
        let shown = two.meanwhile(to_her.shows(id, is(WAITS))).await;
        assert_eq!(shown.actions, [MessageAction::Forward, MessageAction::Recall]);
    }
    // It leaves no trace, and nobody hears of it.
    two.hers.recall(oh.clone()).await.unwrap();
    to_her.items.shows(|items| in_words(items) == ["one", "two"]).await;
    assert_eq!(two.hers.recall(oh).await.unwrap_err().code, NOT_FOUND);
    two.alice_has_a_server(true).await;
    two.meanwhile(to_her.shows(&one, is(SendState::Sent))).await;
    let all = |items: &Vec<TimelineItem>| in_words(items) == ["one", "two"];
    two.meanwhile(to_him.items.shows(all)).await;
}

/// The others go past a message that the server does not take.
#[tokio::test]
async fn a_message_that_did_not_go_waits_for_the_user() {
    use MessageAction::{Forward, Recall, SendNow};
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let error = UsirError::new(ErrorKind::InvalidInput, "M_TOO_LARGE", "too large");
    two.world.matrix.refuse_messages(Some(error.clone()));
    let one = two.hers.send(write("one")).await.unwrap();
    let failed = SendState::Failed { error };
    let shown = two.meanwhile(to_her.shows(&one, is(failed))).await;
    assert_eq!(shown.actions, [SendNow, Forward, Recall]);
    two.world.matrix.refuse_messages(None);
    let last = two.hers.send(write("two")).await.unwrap();
    to_her.shows(&last, is(SendState::Sent)).await;

    two.hers.send_now(one.clone()).await.unwrap();
    to_her.shows(&one, is(SendState::Sent)).await;
    for pane in [&mut to_her, &mut to_him] {
        pane.items.shows(|items| in_words(items) == ["two", "one"]).await;
    }
    // Once more does nothing.
    two.hers.send_now(one).await.unwrap();
    assert_eq!(
        two.hers.send_now("$nothing".to_owned()).await.unwrap_err().code,
        NOT_FOUND
    );
}

/// The server refuses it again before the page has heard that it went once
/// more: then the page hears of nothing, and does not show that it goes.
#[tokio::test]
async fn a_message_is_as_far_as_the_page_has_heard() {
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let error = UsirError::new(ErrorKind::InvalidInput, "M_TOO_LARGE", "too large");
    two.world.matrix.refuse_messages(Some(error.clone()));
    let one = two.hers.send(write("one")).await.unwrap();
    let failed = SendState::Failed { error };
    two.meanwhile(to_her.shows(&one, is(failed.clone()))).await;

    let messages = two.hers.now().await.unwrap();
    two.world.matrix.hold_answers_to_messages(true);
    two.hers.send_now(one.clone()).await.unwrap();
    to_her.shows(&one, is(SendState::Sending)).await;
    let id = MessageId::new(one);
    let record = messages
        .archive
        .message(&messages.place.id, &id)
        .await
        .unwrap()
        .unwrap();
    let shows = || messages.view(&record).sending;
    assert_eq!(shows(), Some(failed));
    assert_eq!(messages.news().next().await, Some(Anew::Message(id)));
    assert_eq!(shows(), Some(SendState::Sending));
}

/// The operator of the server suspends the account before the message has
/// gone.
#[tokio::test]
async fn a_message_waits_for_the_end_of_a_suspension() {
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    two.alice_has_a_server(false).await;
    let one = two.hers.send(write("one")).await.unwrap();
    two.world.suspend(&two.alice.user, true);
    two.alice_has_a_server(true).await;
    let error = UsirError::suspended();
    let shown = two.meanwhile(to_her.shows(&one, is(SendState::Failed { error }))).await;
    assert_eq!(shown.actions, [MessageAction::Recall]);
    two.world.suspend(&two.alice.user, false);
    two.meanwhile(to_her.shows(&one, is(SendState::Sent))).await;
    two.meanwhile(to_him.items.shows(|items| in_words(items) == ["one"]))
        .await;
}

/// Alice takes back what she has written, and as the owner deletes what Bob
/// has.
#[tokio::test]
async fn what_is_taken_back_is_gone_on_both_phones() {
    use crate::api::conversation::RecalledBy;
    use MessageAction::{Forward, Quote, Recall};
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let one = two.hers.send(write("one")).await.unwrap();
    // The phone knows what the others call it.
    let has_a_name = |view: &MessageView| view.actions.contains(&Quote);
    to_her.shows(&one, has_a_name).await;
    to_him.items.shows(|items| in_words(items) == ["one"]).await;

    // The server does not do it, so it stands again.
    let error = UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, "not now");
    two.world.matrix.refuse_messages(Some(error.clone()));
    two.hers.recall(one.clone()).await.unwrap();
    let refused = is(SendState::NotRecalled { error });
    let shown = two.meanwhile(to_her.shows(&one, refused)).await;
    assert_eq!(
        (shown.content, shown.actions),
        (says("one"), vec![Quote, Forward, Recall])
    );
    two.world.matrix.refuse_messages(None);

    let gone = |by| move |view: &MessageView| view.content == MessageContent::Recalled { by };
    two.hers.recall(one.clone()).await.unwrap();
    let shown = to_her.shows(&one, gone(RecalledBy::Sender)).await;
    assert_eq!((shown.sending, shown.actions), (Some(SendState::Sent), vec![]));
    let event = two.hers.message(&one).await.unwrap().event_id.unwrap().to_string();
    two.meanwhile(to_him.shows(&event, gone(RecalledBy::Sender))).await;

    let his = two.his.send(write("two")).await.unwrap();
    to_him.shows(&his, has_a_name).await;
    let event = two.his.message(&his).await.unwrap().event_id.unwrap().to_string();
    let shown = to_her.shows(&event, |_| true).await;
    assert_eq!(shown.content, says("two"));
    two.hers.delete(event.clone()).await.unwrap();
    to_her.shows(&event, gone(RecalledBy::Admin)).await;
    two.meanwhile(to_him.shows(&his, gone(RecalledBy::Admin))).await;
}

/// The operator of the server deletes a message that somebody reported. The
/// phones that have it keep it when it is encrypted, and say so. Whoever wrote
/// it can ask why.
#[tokio::test]
async fn the_operator_deletes_a_message_that_is_encrypted() {
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let events = two.alice_writes(["one", "two"].map(str::to_owned)).await;
    let [one, other] = [&events[0], &events[1]].map(ToString::to_string);
    for pane in [&mut to_her, &mut to_him] {
        pane.items.shows(|items| in_words(items) == ["one", "two"]).await;
        assert!(!pane.shows(&one, |_| true).await.deleted_by_operator);
    }
    assert_eq!(two.hers.deletion(one.clone()).await.unwrap(), None);

    let (server, words) = (
        &two.world.server,
        "这个二维码收了押金就不见了。\n觉得删错了，就写信来。",
    );
    let reason = Some(usir_types::ReportReason::Scam);
    let at_ms = two.world.clock.now().as_millis();
    server
        .delete_message(&two.hers.place.room, &events[0], reason, Some(words))
        .unwrap();
    for pane in [&mut to_her, &mut to_him] {
        let shown = pane.shows(&one, |view| view.deleted_by_operator).await;
        assert_eq!(shown.content, says("one"));
        assert!(!pane.shows(&other, |_| true).await.deleted_by_operator);
    }
    let told = two.hers.deletion(one.clone()).await.unwrap().unwrap();
    let expected = MessageDeletion {
        at_ms,
        reason: Some(ReportReason::Scam),
        message: Some(words.to_owned()),
    };
    assert_eq!(told, expected);
    assert_eq!(format!("{told:?}"), "MessageDeletion { .. }");
    // Nobody has deleted the other one, and he did not write it.
    assert_eq!(two.hers.deletion(other).await.unwrap(), None);
    assert_eq!(two.his.deletion(one.clone()).await.unwrap(), None);

    two.world.suspend(&two.alice.user, true);
    assert_eq!(two.hers.deletion(one.clone()).await.unwrap(), Some(expected));
    server.set_reachable(false);
    assert_eq!(two.hers.deletion(one).await.unwrap_err().code, codes::NETWORK);
    assert_eq!(two.hers.deletion("$9".to_owned()).await.unwrap_err().code, NOT_FOUND);
}

/// In an open community nothing is encrypted: what the operator deletes is
/// gone on every phone, and whoever wrote it can still ask why.
#[tokio::test]
async fn the_operator_deletes_a_message_that_is_not_encrypted() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates_for("读书会", Join::Open).await;
    let hers = alice.channel(&id, "general").await;
    let mut to_her = Pane::of(&hers, WindowStart::Latest).await;
    // Before a sync has brought the channel, the phone does not send there.
    to_her.window.load_older().await;
    let one = hers.send(write("one")).await.unwrap();
    // The phone knows what the others call it.
    let has_a_name = |view: &MessageView| view.actions.contains(&MessageAction::Quote);
    assert_eq!(to_her.shows(&one, has_a_name).await.content, says("one"));
    let event = hers.message(&one).await.unwrap().event_id.unwrap();
    world
        .server
        .delete_message(&hers.place.room, &event, None, None)
        .unwrap();
    let by = crate::api::conversation::RecalledBy::Operator;
    let shown = to_her
        .shows(&one, |view| view.content == MessageContent::Recalled { by })
        .await;
    assert_eq!((shown.deleted_by_operator, shown.actions), (false, vec![]));
    let told = hers.deletion(one).await.unwrap().unwrap();
    assert_eq!((told.reason, told.message), (None, None));
}

#[tokio::test]
async fn what_the_phone_has_missed_comes_when_the_user_wants_to_see_it() {
    let two = Two::meet().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    two.alice_writes(numbers(1..=1)).await;
    to_him.items.shows(|items| in_words(items) == ["1"]).await;
    let more = WindowEdges {
        older: WindowEdge::More,
        newer: WindowEdge::End { start: None },
    };
    to_him.edges.shows(|edges| *edges == more).await;

    // A sync brings the last ones only.
    two.bob.has_network(false).await;
    two.alice_writes(numbers(2..=30)).await;
    two.bob.has_network(true).await;
    let expected = [numbers(1..=1), vec!["…".to_owned()], numbers(21..=30)].concat();
    let items = to_him.items.shows(|items| in_words(items) == expected).await;
    let TimelineItem::Gap { id, state } = &items[1] else {
        panic!("{items:?}");
    };
    assert_eq!(*state, GapState::Open);
    to_him.window.fill_gap(id.clone()).await;
    to_him.items.shows(|items| in_words(items) == numbers(1..=30)).await;

    to_him.window.load_older().await;
    let is_all = |edges: &WindowEdges| matches!(edges.older, WindowEdge::End { start: Some(_) });
    let edges = to_him.edges.shows(is_all).await;
    let start = Some(HistoryStart::Beginning);
    assert_eq!(edges.older, WindowEdge::End { start });
}

/// What is new begins above what is missing, and not at the first message that
/// a sync has brought.
#[tokio::test]
async fn what_is_new_can_begin_with_what_the_phone_has_missed() {
    let two = Two::meet().await;
    let nowhere = WindowPlace {
        message_id: None,
        first_unread: None,
    };
    // Nothing from before he came is new to him.
    let mut to_him = Pane::of(&two.his, WindowStart::FirstUnread).await;
    assert_eq!(to_him.window.place(), nowhere);
    let first = two.alice_writes(numbers(1..=1)).await;
    to_him.shows(first[0].as_str(), |_| true).await;
    two.his.mark_read(first[0].to_string()).await.unwrap();

    two.bob.has_network(false).await;
    let events = two.alice_writes(numbers(2..=30)).await;
    two.bob.has_network(true).await;
    to_him.shows(events[28].as_str(), |_| true).await;
    // One that is open has told where the user was.
    assert_eq!(to_him.window.place(), nowhere);
    let mut to_him = Pane::of(&two.his, WindowStart::FirstUnread).await;
    let items = to_him.items.shows(|_| true).await;
    let TimelineItem::Gap { id, .. } = &items[1] else {
        panic!("{items:?}");
    };
    let at_the_gap = WindowPlace {
        message_id: Some(id.clone()),
        first_unread: Some(id.clone()),
    };
    assert_eq!(to_him.window.place(), at_the_gap);
    to_him.window.fill_gap(id.clone()).await;
    to_him.items.shows(|items| in_words(items) == numbers(1..=30)).await;
    assert_eq!(to_him.window.place().first_unread, Some(events[0].to_string()));
}

/// Whoever goes to a message that another one quotes gets what comes after it
/// as well.
#[tokio::test]
async fn a_quoted_message_comes_from_the_server() {
    let two = Two::meet().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    two.bob.has_network(false).await;
    let events = two.alice_writes(numbers(1..=30)).await;
    let mut answer = text("What was that?");
    answer[RELATES] = json!({ "m.in_reply_to": { "event_id": events[4] } });
    let answer = two.alice_sends(answer).await;
    two.bob.has_network(true).await;

    let is_there = |view: &MessageView| view.quote.as_ref().is_some_and(|quote| quote.quoted.is_some());
    let quote = to_him.shows(answer.as_str(), is_there).await.quote.unwrap();
    let quoted = quote.quoted.unwrap();
    assert_eq!((quoted.text.as_deref(), quoted.outgoing), (Some("5"), false));
    // It is there to be quoted, not to be read.
    let items = to_him.items.shows(|_| true).await;
    assert_eq!(in_words(&items)[..2], ["22", "23"]);

    let start = WindowStart::Message {
        message_id: quote.message_id.clone(),
    };
    let mut there = Pane::of(&two.his, start).await;
    assert_eq!(there.window.place().message_id, Some(quote.message_id));
    // A page of the server has those before it, too.
    let expected = [numbers(1..=30), vec!["What was that?".to_owned()]].concat();
    there.items.shows(|items| in_words(items) == expected).await;
    // There is none that the server does not have.
    let start = WindowStart::Message {
        message_id: "$nothing".to_owned(),
    };
    let refused = two.his.open_window(start).await.err().unwrap();
    assert_eq!(refused.code, NOT_FOUND);
}

/// As when the user reads in the underground.
#[tokio::test]
async fn a_quoted_message_comes_once_the_server_can_be_reached() {
    let two = Two::meet().await;
    two.bob.has_network(false).await;
    let events = two.alice_writes(numbers(1..=20)).await;
    let mut answer = text("What was that?");
    answer[RELATES] = json!({ "m.in_reply_to": { "event_id": events[0] } });
    let answer = two.alice_sends(answer).await;
    two.bob.has_network(true).await;
    Pane::of(&two.his, WindowStart::Latest)
        .await
        .shows(answer.as_str(), |_| true)
        .await;

    two.bob.has_network(false).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let quote = to_him.shows(answer.as_str(), |_| true).await.quote.unwrap();
    assert_eq!(quote.quoted, None);
    two.bob.has_network(true).await;
    let says_one = |quote: &Quote| {
        quote
            .quoted
            .as_ref()
            .is_some_and(|quoted| quoted.text.as_deref() == Some("1"))
    };
    to_him
        .shows(answer.as_str(), |view| view.quote.as_ref().is_some_and(says_one))
        .await;
}

#[tokio::test]
async fn a_message_opens_once_its_key_is_there() {
    let two = Two::meet().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let (room, server) = (&two.his.place.room, &two.world.matrix);
    server.delay_room_keys(room, &two.bob.user).unwrap();
    let event = two.alice_sends(text("Hi")).await;
    let sealed = to_him.shows(event.as_str(), |_| true).await;
    assert!(matches!(sealed.content, MessageContent::Unreadable { .. }));
    server.deliver_room_keys(room, &two.bob.user).unwrap();
    to_him.shows(event.as_str(), |view| view.content == says("Hi")).await;
}

/// Whoever wrote it may not have heard yet that Bob is there, and does not give
/// him the key later.
#[tokio::test]
async fn a_message_from_when_this_phone_had_only_just_come_says_why_it_has_no_key() {
    let two = Two::meet().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let (room, server) = (&two.his.place.room, &two.world.matrix);
    server.delay_room_keys(room, &two.bob.user).unwrap();
    let sealed = async |to_him: &mut Pane, reason| {
        let event = two.alice_sends(text("Hi")).await;
        let sealed = to_him.shows(event.as_str(), |_| true).await;
        assert_eq!(sealed.content, MessageContent::Unreadable { reason });
        event
    };
    let first = sealed(&mut to_him, UnreadableReason::NotThereYet).await;
    two.world.clock.advance(Duration::from_mins(1));
    sealed(&mut to_him, UnreadableReason::KeyMissing).await;
    // It may come nevertheless.
    server.deliver_room_keys(room, &two.bob.user).unwrap();
    to_him.shows(first.as_str(), |view| view.content == says("Hi")).await;
}

#[tokio::test]
async fn a_message_goes_on_to_other_conversations() {
    let two = Two::meet().await;
    let id = two.talk_in_private().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let event = two.alice_sends(text("Hi")).await;
    to_him.shows(event.as_str(), |_| true).await;
    let core = &two.bob.phone.core;
    let to_her = || ForwardTarget::Chat { chat_id: id.clone() };
    forward(core, &two.his, event.as_str(), to_her()).await.unwrap();
    let chat = Chat::open(two.alice.phone.core.clone(), id.clone()).await.unwrap();
    let mut hers = Pane::of(&chat, WindowStart::Latest).await;
    hers.items
        .shows(|items| {
            let last = items.last();
            matches!(last, Some(TimelineItem::Message { message }) if message.content == says("Hi") && !message.outgoing)
        })
        .await;

    // Or to another channel, by whoever may write there.
    let community_id = two.hers.place.community.id();
    let announcements = || ForwardTarget::Channel {
        community_id: community_id.clone(),
        key: "announcements".to_owned(),
    };
    let refused = forward(core, &two.his, event.as_str(), announcements()).await;
    assert_eq!(refused.unwrap_err().code, codes::M_FORBIDDEN);
    let hers = &two.alice.phone.core;
    forward(hers, &two.hers, event.as_str(), announcements()).await.unwrap();
    let there = two.bob.channel(&community_id, "announcements").await;
    let mut there = Pane::of(&there, WindowStart::Latest).await;
    there.items.shows(|items| in_words(items) == ["Hi"]).await;

    // Nothing that is not there goes anywhere, and nothing to nobody.
    let refused = forward(core, &two.his, "$nothing", to_her()).await;
    assert_eq!(refused.unwrap_err().code, NOT_FOUND);
    let nobody = ForwardTarget::Chat {
        chat_id: "nobody".to_owned(),
    };
    let refused = forward(core, &two.his, event.as_str(), nobody).await;
    assert_eq!(refused.unwrap_err().code, NOT_FOUND);
}

#[tokio::test]
async fn a_conversation_is_on_the_screen_while_its_page_is_open() {
    let two = Two::meet().await;
    let id = two.bob_asks_for_a_chat().await;
    let core = two.bob.phone.core.clone();
    let place = two.his.place.clone();
    let rooms = [place.room, RoomId::new(id.strip_prefix("dm/").unwrap())];
    let shown = || rooms.each_ref().map(|room| core.is_on_screen(room));

    assert_eq!(shown(), [true, false]);
    let chat = Chat::open(core.clone(), id.clone()).await.unwrap();
    assert_eq!(shown(), [true, true]);
    core.set_foreground(false);
    assert_eq!(shown(), [false, false]);
    core.set_foreground(true);
    // A call that goes on for a while keeps what the page has closed.
    two.his.close();
    assert_eq!(shown(), [false, true]);
    chat.close();
    assert_eq!(shown(), [false, false]);
    let his = Channel::open(core.clone(), place.community.clone(), place.key.clone()).await;
    let chat = Chat::open(core.clone(), id.clone()).await.unwrap();
    assert_eq!(shown(), [true, true]);
    drop(his);
    assert_eq!(shown(), [false, true]);
    drop(chat);
    assert_eq!(shown(), [false, false]);

    // As when a message is forwarded there.
    let _channel = Channel::find(core.clone(), place.community, place.key).await.unwrap();
    let _chat = Chat::find(core.clone(), id).await.unwrap();
    assert_eq!(shown(), [false, false]);
}
