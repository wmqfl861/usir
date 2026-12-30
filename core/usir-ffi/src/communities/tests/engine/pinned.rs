// SPDX-License-Identifier: AGPL-3.0-only

//! The pinned announcements, from what the owner pins to what every phone
//! shows.

use usir_community::codes::TOO_MANY_PINNED;
use usir_core::channels::{self, Start};
use usir_types::MessageId;
use usir_types::archive::{RecalledBy, Window};
use usir_types::matrix::{KeyRule, TimelineGap};

use super::*;

/// An open community of Alice, and the room of its announcements channel.
async fn open_community(world: &World) -> (App, String, RoomId) {
    let alice = App::of(world, "alice").await;
    let id = alice.creates("读书会", JoinMode::Open).await;
    let mut channels = alice.is_in(&id).await.channels.into_iter();
    let channel = channels.find(|channel| channel.kind == ChannelKind::Announcement);
    let room = RoomId::new(channel.unwrap().room_id.unwrap());
    (alice, id, room)
}

impl Reconciler {
    /// Announces this many numbers.
    async fn announces(&self, room: &RoomId, count: usize) -> Vec<EventId> {
        self.service.set_key_rule(room, KeyRule::Unencrypted).await.unwrap();
        let mut events = Vec::new();
        for number in 0..count {
            let text = json!({ "msgtype": "m.text", "body": number.to_string() });
            let sent = self.service.send_message(room, "m.room.message", text);
            events.push(sent.await.unwrap());
        }
        events
    }

    /// Pins these, as another app can, and whatever they are.
    async fn pins(&self, room: &RoomId, events: &[EventId]) {
        let pinned = StateEvent::new("m.room.pinned_events", json!({ "pinned": events }));
        self.service.send_state(room, pinned).await.unwrap();
    }

    /// Pins as many as can be, none of which is there.
    async fn pins_nothing(&self, room: &RoomId) {
        let nowhere: Vec<EventId> = (0..10).map(|n| EventId::new(format!("$nowhere-{n}"))).collect();
        self.pins(room, &nowhere).await;
    }
}

impl App {
    /// Comes into the community and its announcements channel, as the first
    /// from a server that knows nothing of what was written there before.
    async fn comes_from_elsewhere(&self, world: &World, id: &str, room: &RoomId) {
        self.api.join_community(id.to_owned()).await.unwrap();
        let user = UserId::new(self.user.clone());
        world.matrix.force_join(room, &user).unwrap();
        world.matrix.forget_messages(room, &user).unwrap();
    }

    /// How many pages of older messages the phone has got there.
    fn pages(&self, world: &World, room: &RoomId) -> usize {
        let user = UserId::new(self.user.clone());
        let pages = world.matrix.pages_of(room, &user).unwrap();
        pages.iter().filter(|page| !page.is_empty()).count()
    }

    /// Why there is nothing before the first message that the phone has
    /// there, if it knows that.
    async fn start(&self, room: &RoomId) -> Option<Start> {
        let archive = self.modules().await.archive;
        channels::start(&*archive, room).await.unwrap()
    }

    /// What the app shows as pinned, to which it listens all the time.
    fn pinned(&self, id: &str) -> Heard<Vec<MessageView>> {
        Heard::of(pinned(&self.phone.core, &named(id).unwrap()))
    }

    /// Announces these one after the other.
    async fn announces<const N: usize>(&self, room: &RoomId, texts: [&str; N]) -> [EventId; N] {
        let mut events = Vec::new();
        for text in texts {
            events.push(self.sends(room, json!({ "msgtype": "m.text", "body": text })).await);
        }
        // What this phone has sent it has as well.
        self.gets(room, events.last().unwrap()).await;
        events.try_into().unwrap()
    }
}

/// Waits until it is so.
async fn becomes(is_so: impl AsyncFn() -> bool) {
    let so = async {
        while !is_so().await {
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
    };
    let so = timeout(&SystemClock, Duration::from_secs(10), so).await;
    so.expect("it does not come to that");
}

/// Long enough for whatever the phone still does to show.
async fn a_moment() {
    SystemClock.sleep(Duration::from_millis(100)).await;
}

/// What the pinned ones say.
fn texts(list: &[MessageView]) -> Vec<&str> {
    let texts = list.iter().map(|message| match &message.content {
        MessageContent::Text { text, .. } => text.as_str(),
        other => panic!("{other:?}"),
    });
    texts.collect()
}

/// What the owner has the app do is over soon, whoever listens.
async fn soon(done: impl Future<Output = Result<(), UsirError>>) {
    let done = timeout(&SystemClock, Duration::from_secs(10), done).await;
    done.expect("it goes on and on").unwrap();
}

#[tokio::test]
async fn what_the_owner_pins_shows_on_every_phone() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let (mut hers, mut his) = (two.alice.pinned(&two.id), two.bob.pinned(&two.id));
    for list in [&mut hers, &mut his] {
        assert_eq!(list.next().await, Some(Vec::new()));
    }
    let _files = GroupFiles::open(&two.alice.phone.core, &named(&two.id).unwrap());
    let [one, other] = two.alice.announces(&two.room, ["one", "two"]).await;

    for (event, expected) in [(&one, &["one"][..]), (&other, &["two", "one"])] {
        soon(page.pin_announcement(event.to_string())).await;
        // The list has it when the call returns.
        assert_eq!(texts(&hers.now().unwrap()), expected);
        his.until(|list| texts(list) == expected).await;
    }
    soon(page.unpin_announcement(one.to_string())).await;
    assert_eq!(texts(&hers.now().unwrap()), ["two"]);
    let list = his.until(|list| list.len() == 1).await;
    let [shown] = &list[..] else {
        unreachable!("it has one");
    };
    assert_eq!((texts(&list), &shown.message_id), (vec!["two"], &other.to_string()));
    let author = shown.sender.as_ref().unwrap();
    assert_eq!((author.role, shown.outgoing), (Some(CommunityRole::Owner), false));
    assert!(shown.sent_at_ms > 0);
}

#[tokio::test]
async fn a_pinned_one_shows_as_it_is_by_now() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let mut his = two.bob.pinned(&two.id);
    let [one, other, reported] = two.alice.announces(&two.room, ["one", "two", "three"]).await;
    for event in [&one, &other, &reported] {
        page.pin_announcement(event.to_string()).await.unwrap();
    }
    his.until(|list| texts(list) == ["three", "two", "one"]).await;

    let nickname = Some("爱丽丝".to_owned());
    page.set_nickname(nickname.clone()).await.unwrap();
    let is_by_her = |message: &MessageView| message.sender.as_ref().unwrap().name == nickname;
    his.until(|list| list.iter().all(is_by_her)).await;
    let mut recalled = two.bob.gets(&two.room, &other).await;
    recalled.recall(RecalledBy::Sender);
    two.bob.keeps(&recalled).await;
    his.until(|list| texts(list) == ["three", "one"]).await;
    // The phones keep the text of this one.
    let delete = two.world.server.delete_message(&two.room, &reported, None, None);
    delete.unwrap();
    his.until(|list| texts(list) == ["one"]).await;
    assert!(two.bob.gets(&two.room, &reported).await.marks().deleted_by_operator);
}

/// The archive has what the phone got one after the other. An announcement
/// from before that comes for this list alone.
#[tokio::test]
async fn one_that_the_phone_does_not_have_comes_from_the_server() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    two.bob.has_network(false).await;
    let numbers: [String; 20] = std::array::from_fn(|number| number.to_string());
    let events = two.alice.announces(&two.room, numbers.each_ref().map(String::as_str));
    let events = events.await;
    for event in &events[..3] {
        page.pin_announcement(event.to_string()).await.unwrap();
    }
    let matrix = two.alice.modules().await.login.device.matrix;
    matrix.redact(&two.room, &events[1]).await.unwrap();

    two.bob.has_network(true).await;
    let mut his = two.bob.pinned(&two.id);
    his.until(|list| texts(list) == ["2", "0"]).await;
    let (archive, channel) = (two.bob.modules().await.archive, ConversationId::of_channel(&two.room));
    let kept = archive.message_of_event(&channel, &events[0]).await;
    assert_eq!(kept.unwrap(), None);

    // As when the user looks at them in the underground.
    two.bob.has_network(false).await;
    let mut his = two.bob.pinned(&two.id);
    assert_eq!(his.next().await, Some(Vec::new()));
    two.bob.has_network(true).await;
    his.until(|list| texts(list) == ["2", "0"]).await;

    // Nothing else had to come for them.
    a_moment().await;
    assert_eq!(two.bob.pages(&two.world, &two.room), 0);
}

/// The server of an open community puts its members into the channels a
/// little later.
#[tokio::test]
async fn nothing_is_pinned_until_the_user_is_in_the_channel() {
    let world = World::new();
    let (alice, id, room) = open_community(&world).await;
    let bob = App::of(&world, "bob").await;
    let [one] = alice.announces(&room, ["one"]).await;
    let page = alice.opens(&id).await;
    page.pin_announcement(one.to_string()).await.unwrap();

    // His phone does not know the community yet.
    let mut his = bob.pinned(&id);
    assert_eq!(his.next().await, Some(Vec::new()));
    bob.api.join_community(id.clone()).await.unwrap();
    assert_eq!(bob.pinned(&id).next().await, Some(Vec::new()));
    world.matrix.force_join(&room, &UserId::new(bob.user.clone())).unwrap();
    his.until(|list| !list.is_empty() && texts(list) == ["one"]).await;
}

/// The server of the first member from there gets what was written before only
/// when somebody asks for it.
#[tokio::test]
async fn one_that_the_server_does_not_know_comes_with_the_older_ones() {
    let world = World::new();
    let (_alice, id, room) = open_community(&world).await;
    let (server, bob) = (Reconciler::of(&world, &id).await, App::of(&world, "bob").await);
    let said = server.announces(&room, 130).await;
    server.pins(&room, &[said[0].clone(), said[120].clone()]).await;

    let mut his = bob.pinned(&id);
    bob.comes_from_elsewhere(&world, &id, &room).await;
    his.until(|list| texts(list) == ["120", "0"]).await;
    assert_eq!(bob.pages(&world, &room), 2);
}

/// The phone does not fetch everything at once for it.
#[tokio::test]
async fn it_goes_back_a_part_of_the_way_at_a_time() {
    let world = World::new();
    let (_alice, id, room) = open_community(&world).await;
    let (server, bob) = (Reconciler::of(&world, &id).await, App::of(&world, "bob").await);
    let said = server.announces(&room, 1100).await;
    server.pins(&room, &said[..1]).await;
    bob.comes_from_elsewhere(&world, &id, &room).await;

    let mut his = bob.pinned(&id);
    becomes(async || bob.pages(&world, &room) == 10).await;
    let [last] = &server.announces(&room, 1).await[..] else {
        unreachable!("it is one");
    };
    server.pins(&room, &[said[0].clone(), last.clone()]).await;
    his.until(|list| list.len() == 1).await;
    // The first one of the tenth page.
    bob.gets(&room, &said[101]).await;
    a_moment().await;
    assert_eq!(bob.pages(&world, &room), 10);

    let mut again = bob.pinned(&id);
    for list in [&mut again, &mut his] {
        list.until(|list| list.len() == 2).await;
    }
    assert_eq!(bob.pages(&world, &room), 12);
}

/// Bob's phone has two gaps in the channel, one from before he came and one
/// from when he was away, of which his server knows nothing. This gives what
/// was announced meanwhile.
async fn with_two_gaps(world: &World, bob: &App, id: &str, room: &RoomId, server: &Reconciler) -> Vec<EventId> {
    server.announces(room, 5).await;
    bob.comes_from_elsewhere(world, id, room).await;
    let hello = server.announces(room, 1).await;
    bob.gets(room, &hello[0]).await;
    bob.has_network(false).await;
    let said = server.announces(room, 20).await;
    world
        .matrix
        .forget_messages(room, &UserId::new(bob.user.clone()))
        .unwrap();
    bob.has_network(true).await;
    bob.gets(room, &said[19]).await;
    assert_eq!(bob.start(room).await, None);
    said
}

/// It begins with the latest gap, and stops once it has come by all that are
/// pinned. One of them was deleted.
#[tokio::test]
async fn it_goes_back_as_far_as_it_has_to() {
    let world = World::new();
    let (_alice, id, room) = open_community(&world).await;
    let (server, bob) = (Reconciler::of(&world, &id).await, App::of(&world, "bob").await);
    let said = with_two_gaps(&world, &bob, &id, &room, &server).await;
    // A device knows a room from its first sync on.
    server.service.sync_once(Duration::ZERO).await.unwrap();
    server.service.redact(&room, &said[2]).await.unwrap();
    server.pins(&room, &[said[2].clone(), said[3].clone()]).await;
    let mut his = bob.pinned(&id);
    his.until(|list| texts(list) == ["3"]).await;
    a_moment().await;
    assert_eq!(bob.pages(&world, &room), 1);
}

/// It goes on with what is missing before.
#[tokio::test]
async fn a_gap_that_the_server_refuses_does_not_stop_it() {
    let world = World::new();
    let (_alice, id, room) = open_community(&world).await;
    let (server, bob) = (Reconciler::of(&world, &id).await, App::of(&world, "bob").await);
    with_two_gaps(&world, &bob, &id, &room, &server).await;
    world.matrix.refuse_gaps();
    server.pins_nothing(&room).await;
    let _his = bob.pinned(&id);
    becomes(async || bob.start(&room).await == Some(Start::Deleted)).await;
}

/// The archive gets a channel a moment after the community has it. What the
/// server learns of until then has to come to the phone all the same.
#[tokio::test]
async fn it_waits_for_the_channel_to_come() {
    let world = World::new();
    let (_alice, id, room) = open_community(&world).await;
    let (server, bob) = (Reconciler::of(&world, &id).await, App::of(&world, "bob").await);
    let said = with_two_gaps(&world, &bob, &id, &room, &server).await;
    server.pins(&room, &said[3..4]).await;
    let last = server.announces(&room, 1).await;
    bob.gets(&room, &last[0]).await;
    let (archive, channel) = (bob.modules().await.archive, ConversationId::of_channel(&room));
    let conversation = archive.conversation(&channel).await.unwrap().unwrap();
    let messages = archive.messages(&channel, Window::Latest { limit: 100 }).await.unwrap();
    let goes = Mutation::DeleteConversation(channel);
    archive.commit(vec![goes]).await.unwrap();
    let mut his = bob.pinned(&id);
    // By then it knows that the server does not have it. Now another phone
    // asks that for older messages.
    a_moment().await;
    let matrix = bob.modules().await.login.device.matrix;
    let older = matrix.fill_gap(&room, &TimelineGap::whole_timeline(), 100).await;
    assert!(older.unwrap().events.iter().any(|event| event.event_id == said[3]));
    let mut comes = vec![Mutation::PutConversation(conversation)];
    comes.extend(messages.into_iter().map(Mutation::PutMessage));
    archive.commit(comes).await.unwrap();
    his.until(|list| texts(list) == ["3"]).await;
}

/// Another app can pin what is no announcement, and the owner sees nothing of
/// it. As long as something is missing on the phone, it may be there.
#[tokio::test]
async fn what_is_nowhere_takes_no_place() {
    let world = World::new();
    let (alice, id, room) = open_community(&world).await;
    let (server, page) = (Reconciler::of(&world, &id).await, alice.opens(&id).await);
    let [one] = alice.announces(&room, ["one"]).await;
    let is_full = async || {
        let pinned = page.pin_announcement(one.to_string()).await;
        pinned.is_err_and(|error| error.code == TOO_MANY_PINNED)
    };
    alice.has_network(false).await;
    server.pins_nothing(&room).await;
    let later = server.announces(&room, 20).await;
    alice.has_network(true).await;
    alice.gets(&room, &later[19]).await;
    assert!(is_full().await);
    alice.modules().await.channels.fetch_older(&room).await.unwrap();
    assert_eq!(alice.start(&room).await, Some(Start::Beginning));
    assert!(is_full().await, "some of the later ones are missing");

    let mut hers = alice.pinned(&id);
    becomes(async || !is_full().await).await;
    hers.until(|list| texts(list) == ["one"]).await;
}

/// It may have been before that.
#[tokio::test]
async fn what_is_nowhere_takes_a_place_when_the_beginning_is_gone() {
    let world = World::new();
    let (alice, id, room) = open_community(&world).await;
    let (server, page) = (Reconciler::of(&world, &id).await, alice.opens(&id).await);
    server.pins_nothing(&room).await;
    let [one] = alice.announces(&room, ["one"]).await;
    world.matrix.refuse_gaps();
    alice.modules().await.channels.fetch_older(&room).await.unwrap();
    assert_eq!(alice.start(&room).await, Some(Start::Deleted));
    let refused = page.pin_announcement(one.to_string()).await.unwrap_err();
    assert_eq!(refused.code, TOO_MANY_PINNED);
}

#[tokio::test]
async fn without_a_login_nothing_is_pinned() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let [one] = two.alice.announces(&two.room, ["one"]).await;
    page.pin_announcement(one.to_string()).await.unwrap();
    let mut hers = two.alice.pinned(&two.id);
    assert_eq!(texts(&hers.next().await.unwrap()), ["one"]);
    two.alice.phone.auth.log_out(true).await.unwrap();
    assert_eq!(hers.next().await, Some(Vec::new()));
    let refused = page.unpin_announcement(one.to_string()).await.unwrap_err();
    assert_eq!(refused, UsirError::no_session());
}

/// A message that a phone sends has an ID of its own there, and none of an
/// event until the server has it.
#[tokio::test]
async fn an_announcement_is_pinned_by_the_id_that_the_app_has() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let [one] = two.alice.announces(&two.room, ["one"]).await;
    let (own, waits) = (MessageId::new("own"), MessageId::new("waits"));
    let kept = two.alice.gets(&two.room, &one).await;
    let archive = two.alice.modules().await.archive;
    let goes = Mutation::DeleteMessage {
        conversation: kept.conversation.clone(),
        id: kept.id.clone(),
    };
    archive.commit(vec![goes]).await.unwrap();
    // Of the others the app has the ID of the event, also of one that the
    // phone does not have.
    page.pin_announcement(one.to_string()).await.unwrap();
    page.unpin_announcement(one.to_string()).await.unwrap();
    let own = MessageRecord { id: own, ..kept };
    let waits = MessageRecord {
        id: waits,
        event_id: None,
        ..own.clone()
    };
    for message in [&own, &waits] {
        two.alice.keeps(message).await;
    }

    let (mut hers, mut his) = (two.alice.pinned(&two.id), two.bob.pinned(&two.id));
    assert_eq!(hers.next().await, Some(Vec::new()));
    page.pin_announcement(own.id.to_string()).await.unwrap();
    let ids = |list: &[MessageView]| {
        list.iter()
            .map(|message| message.message_id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&hers.now().unwrap()), [own.id.to_string()]);
    assert_eq!(ids(&his.until(|list| !list.is_empty()).await), [one.to_string()]);
    for nothing in [waits.id.as_str(), "$nothing"] {
        let refused = page.pin_announcement(nothing.to_owned()).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound);
    }
    page.unpin_announcement(own.id.to_string()).await.unwrap();
    assert_eq!(hers.now(), Some(Vec::new()));
    his.until(Vec::is_empty).await;
}
