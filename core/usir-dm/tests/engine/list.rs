// SPDX-License-Identifier: AGPL-3.0-only

//! What the app shows of the chats: read from the archive, with or without an
//! engine.

use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use serde_json::json;
use usir_dm::delivery::Path;
use usir_dm::engine::{ChatState, NEVER_SERVER};
use usir_dm::view::{self, ChatRow, ChatView};
use usir_testkit::transport::{LinkConditions, LoopbackLink};
use usir_types::archive::{Archive, ConversationKind, ConversationRecord, Mutation};
use usir_types::{Clock, ConversationId, RoomId};

use crate::channels::{apps_open, connected};
use crate::world::{Phone, RECALLED, World, body_of, said, start_with, talking};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

/// The latest message of a chat as the list of `phone` shows it: whether it
/// is the user's own, its text, and which way it came.
fn latest(phone: &Phone, chat: &ConversationId) -> Option<(bool, String, Vec<Path>)> {
    let latest = row(phone, chat).latest?;
    Some((
        latest.is_own,
        body_of(&latest.message),
        latest.paths.into_iter().collect(),
    ))
}

fn row(phone: &Phone, chat: &ConversationId) -> ChatRow {
    let mut rows = phone.list().into_iter();
    rows.find(|row| row.chat.id == *chat).expect("the chat is in the list")
}

/// The chats of `phone` in the order of the list.
fn order(phone: &Phone) -> Vec<ConversationId> {
    phone.list().into_iter().map(|row| row.chat.id).collect()
}

/// What a page that follows one chat gets to see since the last time; `None`
/// at the end.
fn news(page: &mut BoxStream<'static, ChatView>) -> Vec<Option<ChatView>> {
    let mut news = Vec::new();
    while let Some(view) = page.next().now_or_never() {
        news.push(view.clone());
        if view.is_none() {
            break;
        }
    }
    news
}

#[test]
fn each_chat_shows_its_latest_message_and_how_many_are_unread() {
    let (mut world, alice, bob, chat) = talking();
    assert_eq!(latest(&alice, &chat), None, "nobody said anything");
    world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        latest(&alice, &chat),
        Some((true, "Hello".to_owned(), vec![Path::Server]))
    );
    assert_eq!(latest(&bob, &chat), None);
    world.pass(SECOND);
    let second = world.send(&alice, &chat, "Are you there?").unwrap();
    world.sync_all(&[&alice, &bob]);
    let shown = (false, "Are you there?".to_owned(), vec![Path::Server]);
    assert_eq!(latest(&bob, &chat), Some(shown.clone()));
    assert_eq!((row(&alice, &chat).chat.unread, row(&bob, &chat).chat.unread), (0, 2));
    world.mark_read(&bob, &chat).unwrap();
    assert_eq!(latest(&bob, &chat), Some(shown));
    assert_eq!(row(&bob, &chat).chat.unread, 0);

    // One that waits took no way yet.
    world.set_online(&bob, false);
    world.pass(SECOND);
    let waits = world.send(&bob, &chat, "Yes").unwrap();
    assert_eq!(latest(&bob, &chat), Some((true, "Yes".to_owned(), vec![])));
    // Taken back, it leaves no trace, and the one before it shows again.
    world.recall(&bob, &chat, &waits).unwrap();
    assert_eq!(latest(&bob, &chat).unwrap().1, "Are you there?");
    // The other one was there, and shows as taken back.
    world.set_online(&bob, true);
    world.recall(&alice, &chat, &second).unwrap();
    world.sync_all(&[&alice, &bob]);
    for (phone, is_own) in [(&alice, true), (&bob, false)] {
        let recalled = (is_own, RECALLED.to_owned(), vec![Path::Server]);
        assert_eq!(latest(phone, &chat), Some(recalled));
    }
}

/// The mark of a message is that of the way that shows the most, so the list
/// has to notice when a later one is added.
#[test]
fn the_ways_of_the_latest_message_are_up_to_date() {
    let (mut world, alice, bob, chat, _shown) = connected();
    world.send(&alice, &chat, "Hello").unwrap();
    for (phone, is_own) in [(&alice, true), (&bob, false)] {
        let direct = (is_own, "Hello".to_owned(), vec![Path::Direct]);
        assert_eq!(latest(phone, &chat), Some(direct));
    }
    // The channel breaks with a message on it, which goes through the server
    // then.
    let links = world.channels(&alice);
    for link in &links {
        link.set_conditions(LinkConditions {
            loss: 1.0,
            ..link.conditions()
        });
    }
    world.send(&alice, &chat, "Did you get this?").unwrap();
    let on = |paths: &[Path]| Some((true, "Did you get this?".to_owned(), paths.to_vec()));
    assert_eq!(latest(&alice, &chat), on(&[Path::Direct]));
    links.iter().for_each(LoopbackLink::disconnect);
    world.set_online(&bob, false);
    world.pass(MINUTE);
    assert_eq!(latest(&alice, &chat), on(&[Path::Direct, Path::Server]));
    world.set_online(&bob, true);
    world.sync_all(&[&alice, &bob]);
    let came = (false, "Did you get this?".to_owned(), vec![Path::Server]);
    assert_eq!(latest(&bob, &chat), Some(came));
}

#[test]
fn the_chat_with_the_latest_activity_comes_first() {
    let mut world = World::new();
    let [alice, bob, carol, dave] = ["alice", "bob", "carol", "dave"].map(|name| world.phone(name));
    let with_bob = world.chat(&alice, &bob);
    world.pass(SECOND);
    let with_carol = world.chat(&alice, &carol);
    world.pass(SECOND);
    assert_eq!(order(&alice), [with_carol.clone(), with_bob.clone()]);
    world.send(&bob, &with_bob, "Hello").unwrap();
    world.sync(&alice);
    assert_eq!(order(&alice), [with_bob.clone(), with_carol.clone()]);
    world.pass(SECOND);
    let from_dave = world.start(&dave, start_with(&alice.user, "It is Dave.")).unwrap();
    world.sync(&alice);
    assert_eq!(order(&alice), [from_dave.clone(), with_bob.clone(), with_carol.clone()]);
    assert_eq!(latest(&alice, &from_dave), None, "the note belongs to the request");
    world.delete(&alice, &with_bob).unwrap();
    world.decline(&alice, &from_dave).unwrap();
    assert_eq!(order(&alice), [with_carol]);
}

#[test]
fn the_list_takes_no_engine() {
    let (mut world, mut alice, bob, chat) = talking();
    let from_carol = {
        let carol = world.phone("carol");
        let chat = world.request(&carol, &alice);
        world.block(&alice, &carol.user).unwrap();
        chat
    };
    world.send(&bob, &chat, "Hello").unwrap();
    world.sync(&alice);
    world.set_default(&alice, NEVER_SERVER, true);
    let list = alice.list();
    let blocks = world.blocks(&alice);
    world.close(&mut alice);

    let clock: Arc<dyn Clock> = Arc::new(world.clock.clone());
    let shown = view::chats(alice.disk.clone(), clock.clone()).next().now_or_never();
    assert_eq!(shown, Some(Some(list.clone())));
    assert_eq!(list.len(), 2);
    for row in &list {
        let disk = alice.disk.clone();
        let mut page = view::chat(disk.clone(), clock.clone(), row.chat.id.clone());
        assert_eq!(news(&mut page), [Some(row.chat.clone())]);
        let id = row.chat.id.clone();
        let chat = world.call(async move { view::read_chat(&*disk, &id).await.unwrap() });
        assert_eq!(chat.as_ref(), Some(&row.chat));
        assert_eq!(row.chat.blocked, row.chat.id == from_carol);
        assert!(row.chat.settings.never_server_on);
    }
    let shown = view::blocks(alice.disk.clone(), clock).next().now_or_never();
    assert_eq!(shown, Some(Some(blocks)));
}

/// What happened while the clock of the phone was ahead does not stay on top,
/// neither while it still is nor once it is right again.
#[test]
fn a_wrong_clock_does_not_upset_the_list() {
    let (mut world, alice, bob, with_bob) = talking();
    let carol = world.phone("carol");
    let with_carol = world.chat(&alice, &carol);
    for step in 0..10 {
        world.set_clock(&alice, 60);
        world.pass(SECOND);
        let other = world.phone(&format!("other{step}"));
        let chat = match step / 2 {
            0 => {
                world.send(&alice, &with_bob, "Hi!").unwrap();
                with_bob.clone()
            }
            1 => {
                world.send(&bob, &with_bob, "Hi!").unwrap();
                world.sync(&alice);
                with_bob.clone()
            }
            2 => world.chat(&alice, &other),
            3 => world.request(&alice, &other),
            _ => world.request(&other, &alice),
        };
        assert_eq!(order(&alice)[0], chat, "{step}");
        world.set_clock(&alice, 60 * (step % 2));
        world.pass(SECOND);
        world.send(&carol, &with_carol, "Hello").unwrap();
        world.sync(&alice);
        assert_eq!(order(&alice)[0], with_carol, "{step}");
    }
}

/// The chats of the last hour stay in their order when the user sets the clock
/// back by an hour, and what comes then is on top.
#[test]
fn the_list_stays_in_order_when_the_clock_is_set_back() {
    for closed in [false, true] {
        for bob_first in [false, true] {
            let (mut world, mut alice, bob, with_bob) = talking();
            let [carol, dave] = ["carol", "dave"].map(|name| world.phone(name));
            let with_dave = world.chat(&alice, &dave);
            world.pass(MINUTE * 90);
            let with_carol = world.chat(&alice, &carol);
            let mut writes = [(&bob, &with_bob), (&carol, &with_carol)];
            if bob_first {
                writes.reverse();
            }
            for (from, chat) in writes {
                world.pass(SECOND);
                world.send(from, chat, "Hello").unwrap();
                world.sync(&alice);
            }
            let [(older, second), (_, first)] = writes;
            let in_order = [first, second, &with_dave].map(Clone::clone);
            assert_eq!(order(&alice), in_order);
            if closed {
                world.close(&mut alice);
            }
            world.set_clock(&alice, -60);
            if closed {
                world.open(&mut alice);
            }
            world.sync(&alice);
            assert_eq!(order(&alice), in_order, "{closed} {bob_first}");
            world.pass(SECOND);
            world.send(older, second, "Hello again").unwrap();
            world.sync(&alice);
            let in_order = [second, first, &with_dave].map(Clone::clone);
            assert_eq!(order(&alice), in_order, "{closed} {bob_first}");
        }
    }
}

/// A new phone reads what the two wrote before it was there. Its clock is
/// behind, and what the user writes then is on top all the same.
#[test]
fn what_a_new_phone_reads_back_does_not_stay_on_top() {
    let (mut world, alice, bob, with_bob) = talking();
    let carol = world.phone("carol");
    let with_carol = world.chat(&alice, &carol);
    world.back_up_keys(&alice);
    world.pass(MINUTE);
    world.send(&bob, &with_bob, "Hi!").unwrap();
    world.sync(&alice);
    // Otherwise it sends that again as soon as the new phone asks.
    world.set_online(&bob, false);
    world.set_new_clocks(-60);
    let alice = world.blank_phone(alice, &[&carol]);
    world.sync(&alice);
    world.restore_keys(&alice);
    assert_eq!(world.messages(&alice, &with_bob).len(), 1);
    assert_eq!(order(&alice), [with_bob.clone(), with_carol.clone()]);
    world.pass(SECOND);
    world.send(&alice, &with_carol, "Hello").unwrap();
    assert_eq!(order(&alice), [with_carol, with_bob]);
}

/// The archive has the channels of the communities as well.
#[test]
fn a_channel_is_not_in_the_list() {
    let (mut world, alice, _bob, chat) = talking();
    let room = RoomId::new("!general:hs1.usir.test");
    let id = ConversationId::of_channel(&room);
    let channel = ConversationRecord {
        id: id.clone(),
        kind: ConversationKind::Channel,
        room_id: Some(room),
        last_activity: world.clock.now(),
        data: json!({}),
    };
    let disk = alice.disk.clone();
    world.call(async move { disk.commit(vec![Mutation::PutConversation(channel)]).await.unwrap() });
    assert_eq!(order(&alice), from_ref(&chat));
    let clock: Arc<dyn Clock> = Arc::new(world.clock.clone());
    let lists = view::chats(alice.disk.clone(), clock.clone()).next().now_or_never();
    assert_eq!(lists.flatten(), Some(alice.list()));
    let mut page = view::chat(alice.disk.clone(), clock, id);
    assert_eq!(news(&mut page), [None]);
}

#[test]
fn a_page_follows_its_chat_until_that_is_gone() {
    let (mut world, alice, bob, chat) = talking();
    let clock: Arc<dyn Clock> = Arc::new(world.clock.clone());
    let follow = |phone: &Phone, chat: &ConversationId| view::chat(phone.disk.clone(), clock.clone(), chat.clone());
    let mut page = follow(&alice, &chat);
    assert_eq!(news(&mut page), [alice.view(&chat)]);
    // Another chat is no news.
    let carol = world.phone("carol");
    let other = world.request(&carol, &alice);
    assert_eq!(news(&mut page), []);

    world.send(&bob, &chat, "Hello").unwrap();
    world.sync(&alice);
    assert_eq!(news(&mut page).pop().flatten().unwrap().unread, 1);
    world.mark_read(&alice, &chat).unwrap();
    assert_eq!(news(&mut page).pop().flatten().unwrap().unread, 0);

    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    let never = news(&mut page).pop().flatten().unwrap();
    assert!(never.settings.never_server_on);
    world.block(&alice, &bob.user).unwrap();
    assert!(news(&mut page).pop().flatten().unwrap().blocked);
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(news(&mut page).pop(), Some(Some(never)));

    world.delete(&alice, &chat).unwrap();
    assert_eq!(news(&mut page), [None]);
    assert_eq!(news(&mut follow(&alice, &chat)), [None]);
    assert_eq!(alice.state(&other), Some(ChatState::Incoming));
}

/// The app shows what it has rather than a list that lacks something, and
/// looks again.
#[test]
fn what_cannot_be_read_is_read_again() {
    let (mut world, alice, bob, chat) = apps_open();
    world.send(&bob, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    let before = alice.list();
    let clock: Arc<dyn Clock> = Arc::new(world.clock.clone());

    // A list that is opened now has nothing to show yet, not no chats.
    alice.disk.set_unreadable(true);
    let mut lists = view::chats(alice.disk.clone(), clock);
    assert_eq!(lists.next().now_or_never(), None);
    world.pass(MINUTE);
    assert_eq!(lists.next().now_or_never(), None);
    alice.disk.set_unreadable(false);
    assert_eq!(lists.next().now_or_never(), None, "it waits a moment");
    world.pass(MINUTE);
    assert_eq!(lists.next().now_or_never(), Some(Some(before.clone())));

    // One that is open stays as it is.
    world.mark_read(&alice, &chat).unwrap();
    alice.disk.set_unreadable(true);
    assert_eq!(alice.list(), before);
    world.pass(MINUTE);
    assert_eq!(alice.list(), before);
    alice.disk.set_unreadable(false);
    world.pass(MINUTE);
    assert_eq!(row(&alice, &chat).chat.unread, 0);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
}
