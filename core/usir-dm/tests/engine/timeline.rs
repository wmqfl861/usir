// SPDX-License-Identifier: AGPL-3.0-only

//! The lines between the messages that say what happened in a chat, and how
//! far the user has read it.

use std::sync::Arc;
use std::time::Duration;

use futures::{FutureExt, StreamExt};
use serde_json::{Value, json};
use usir_dm::delivery::{Delivery, MSG};
use usir_dm::engine::{ChatAlert, ChatState, StartChat};
use usir_dm::events::RECALL;
use usir_dm::view;
use usir_types::archive::{ImportSource, MessageRecord, Mutation, TimelineNote};
use usir_types::error::codes;
use usir_types::{Archive, Clock, ConversationId, MatrixGateway, MessageId, Timestamp};

use crate::network::Call;
use crate::trust::message;
use crate::world::{Phone, World, body_of, room_of, said, start, start_with, talking};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);

/// Everything in a chat, in order: the messages with who wrote them, and the
/// lines with who did it.
fn shown(world: &mut World, phone: &Phone, chat: &ConversationId) -> Vec<(String, String)> {
    let what = |record: &MessageRecord| match record.note() {
        Some(note) => format!("{note:?}"),
        None => body_of(record),
    };
    let timeline = world.timeline(phone, chat).into_iter();
    timeline
        .map(|record| (record.sender.localpart().unwrap().to_owned(), what(&record)))
        .collect()
}

/// The time of the only line that says `note`.
fn time_of(world: &mut World, phone: &Phone, chat: &ConversationId, note: TimelineNote) -> Timestamp {
    let timeline = world.timeline(phone, chat).into_iter();
    let lines: Vec<_> = timeline
        .filter(|record| record.note().as_ref() == Some(&note))
        .collect();
    assert_eq!(lines.len(), 1, "{note:?}");
    lines[0].timestamp
}

/// Why a server takes its accounts out of the chats with those of a server
/// that its operator has blocked.
fn blocked() -> Value {
    json!({
        "v": 1,
        "event_id": "$blocked",
        "error": { "errcode": "USIR_GOVERNANCE_SERVER_BLOCKED", "error": "the server is blocked" },
    })
}

/// The server takes the account of `phone` out of a chat.
fn take_out(world: &mut World, phone: &Phone, chat: &ConversationId) {
    let (server, room) = (phone.client(), room_of(chat));
    world.call(async move { server.leave(&room).await.unwrap() });
}

#[test]
fn both_phones_show_when_the_chat_started() {
    for note in [None, Some("It is Alice.")] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let request = StartChat {
            note: note.map(str::to_owned),
            ..start(&bob.user)
        };
        let chat = world.start(&alice, request).unwrap();
        world.sync_all(&[&alice, &bob]);
        for phone in [&alice, &bob] {
            assert_eq!(shown(&mut world, phone, &chat), [], "he has not accepted");
        }

        world.pass(HOUR);
        let accepted = world.clock.now();
        world.accept(&bob, &chat).unwrap();
        world.pass(HOUR);
        world.sync_all(&[&alice, &bob]);
        world.send(&bob, &chat, "Hi!").unwrap();
        world.sync(&alice);
        world.send(&alice, &chat, "How are you?").unwrap();
        world.sync_all(&[&bob, &alice]);
        let mut all = said(&[("bob", "ChatStarted"), ("bob", "Hi!"), ("alice", "How are you?")]);
        all.splice(..0, note.map(|note| ("alice".to_owned(), note.to_owned())));
        for phone in [&alice, &bob] {
            assert_eq!(shown(&mut world, phone, &chat), all);
            assert_eq!(time_of(&mut world, phone, &chat, TimelineNote::ChatStarted), accepted);
        }
    }
}

#[test]
fn the_app_knows_whether_the_beginning_of_a_chat_is_there() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let begins_here = |world: &mut World, disk: Arc<dyn Archive>| {
        let chat = chat.clone();
        world.call(async move { view::begins_here(&*disk, &chat).await.unwrap() })
    };
    for phone in [&alice, &bob] {
        assert!(begins_here(&mut world, phone.disk.clone()), "there are no messages yet");
    }
    world.accept(&bob, &chat).unwrap();
    assert!(begins_here(&mut world, alice.disk.clone()), "she has not heard of it");
    world.sync(&alice);
    world.send(&bob, &chat, "Hello").unwrap();
    world.sync(&alice);
    let over = |world: &mut World| world.delete(&bob, &chat).unwrap();
    for (state, happens) in [(ChatState::Active, None), (ChatState::PeerLeft, Some(over))] {
        if let Some(happens) = happens {
            happens(&mut world);
            world.sync(&alice);
        }
        assert_eq!(alice.state(&chat), Some(state));
        assert!(begins_here(&mut world, alice.disk.clone()));
        // A phone that found the chat on the server has only what came since.
        let new: Arc<dyn Archive> = Arc::new(alice.disk.copy());
        let start = Mutation::DeleteMessage {
            conversation: chat.clone(),
            id: Delivery::started_id(),
        };
        let writes = new.clone();
        world.call(async move { writes.commit(vec![start]).await.unwrap() });
        assert!(!begins_here(&mut world, new));
    }
}

#[test]
fn nothing_but_the_note_comes_before_the_start_whatever_the_clocks_say() {
    for note in [None, Some("It is Alice.")] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let request = StartChat {
            note: note.map(str::to_owned),
            ..start(&bob.user)
        };
        let chat = world.start(&alice, request).unwrap();
        world.sync(&bob);
        world.pass(MINUTE);
        // Bob's phone is an hour behind his server.
        let gate = bob.network.hold_answer(Call::Join);
        let accepting = world.begin(bob.accepting(&chat));
        let now = world.clock.now();
        world.clock.set(now.saturating_sub(HOUR));
        gate.open();
        world.run();
        accepting.answer().unwrap().unwrap();
        world.send(&bob, &chat, "Hi!").unwrap();
        world.clock.set(now);
        world.sync_all(&[&alice, &bob]);

        let mut all = said(&[("bob", "ChatStarted"), ("bob", "Hi!")]);
        all.splice(..0, note.map(|note| ("alice".to_owned(), note.to_owned())));
        for phone in [&alice, &bob] {
            assert_eq!(shown(&mut world, phone, &chat), all, "{}", phone.user);
        }
    }
}

/// The users set their clocks wrong by so many minutes. The servers know what
/// time it is.
#[test]
fn a_chat_reads_the_same_on_phones_whose_clocks_are_wrong() {
    for (hers, his) in [(60, 0), (-60, 0), (0, 60), (0, -60), (60, -60), (-60, 60)] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        world.set_clock(&alice, hers);
        world.set_clock(&bob, his);
        let chat = world.start(&alice, start_with(&bob.user, "It is Alice.")).unwrap();
        world.sync_all(&[&alice, &bob]);
        world.pass(MINUTE);
        world.accept(&bob, &chat).unwrap();
        world.sync_all(&[&alice, &bob]);
        let mut all = said(&[("alice", "It is Alice."), ("bob", "ChatStarted")]);
        for (from, text) in [
            (&bob, "Hi!"),
            (&alice, "How are you?"),
            (&alice, "Bob?"),
            (&bob, "Fine."),
        ] {
            world.pass(SECOND);
            world.send(from, &chat, text).unwrap();
            world.sync_all(&[&alice, &bob]);
            all.push((from.user.localpart().unwrap().to_owned(), text.to_owned()));
        }
        for phone in [&alice, &bob] {
            assert_eq!(shown(&mut world, phone, &chat), all, "{hers} {his}: {}", phone.user);
        }
    }
}

#[test]
fn the_start_that_a_backup_brings_makes_way_for_what_came_before_it() {
    let (mut world, alice, bob, chat) = talking();
    let backup = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.sync_all(&[&alice, &bob]);
    // Bob's phone is an hour behind the servers.
    let now = world.clock.now();
    world.clock.set(now.saturating_sub(HOUR));
    world.send(&bob, &chat, "Hi!").unwrap();
    world.clock.set(now);
    world.sync(&alice);
    assert_eq!(shown(&mut world, &alice, &chat), said(&[("bob", "Hi!")]));
    for _ in 0..2 {
        world.import(&mut alice, &backup, ImportSource::File);
        let all = said(&[("bob", "ChatStarted"), ("bob", "Hi!")]);
        assert_eq!(shown(&mut world, &alice, &chat), all);
    }
}

#[test]
fn nothing_comes_after_the_end_whatever_the_clocks_say() {
    let (mut world, mut alice, bob, chat) = talking();
    world.pass(MINUTE);
    let left = world.clock.now();
    // Bob's phone is some minutes ahead of the servers.
    let ahead = left.saturating_add(4 * MINUTE);
    world.clock.set(ahead);
    world.send(&bob, &chat, "Good-bye").unwrap();
    world.clock.set(left);
    world.delete(&bob, &chat).unwrap();
    alice.network.hold_keys();
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    let over = said(&[("bob", "ChatStarted"), ("bob", "PeerLeft")]);
    assert_eq!(shown(&mut world, &alice, &chat), over);
    assert_eq!(time_of(&mut world, &alice, &chat, TimelineNote::PeerLeft), left);

    // The line knows its place after a restart, too.
    world.restart(&mut alice);
    alice.network.bring_keys();
    world.pass(HOUR);
    let all = said(&[("bob", "ChatStarted"), ("bob", "Good-bye"), ("bob", "PeerLeft")]);
    assert_eq!(shown(&mut world, &alice, &chat), all);
    assert_eq!(time_of(&mut world, &alice, &chat, TimelineNote::PeerLeft), ahead);
}

#[test]
fn a_line_is_as_late_as_what_it_tells_of() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    // Her phone hears at once that she came in, that Bob was invited, and
    // that he did come.
    world.pass(HOUR);
    let accepted = world.clock.now();
    world.accept(&bob, &chat).unwrap();
    world.pass(HOUR);
    world.sync(&alice);
    let started = time_of(&mut world, &alice, &chat, TimelineNote::ChatStarted);
    assert!((accepted..=world.clock.now()).contains(&started));

    // She hears at once of something else and that he left.
    for goes_carol in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        let (server, room, carol) = (world.server.clone(), room_of(&chat), world.phone("carol"));
        server.force_join(&room, &carol.user).unwrap();
        world.sync(&alice);
        world.pass(MINUTE);
        if goes_carol {
            let hers = carol.client();
            world.call(async move { hers.leave(&room).await.unwrap() });
        } else {
            server.set_global_name(&bob.user, Some("Robert")).unwrap();
        }
        world.pass(HOUR);
        let left = world.clock.now();
        world.delete(&bob, &chat).unwrap();
        world.pass(HOUR);
        world.sync(&alice);
        let over = time_of(&mut world, &alice, &chat, TimelineNote::PeerLeft);
        assert!((left..=world.clock.now()).contains(&over), "{goes_carol}");
    }
}

#[test]
fn a_server_whose_clock_is_ahead_moves_no_line_into_the_future() {
    // Nor does the phone, whose clock may be ahead of all the others.
    for hers in [0, 120] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        world.set_clock(&alice, hers);
        let while_ahead = |world: &mut World, change: &mut dyn FnMut(&mut World)| {
            let now = world.clock.now();
            world.clock.set(now.saturating_add(HOUR));
            change(world);
            world.clock.set(now);
            world.sync(&alice);
            now
        };
        let chat = world.request(&alice, &bob);
        let now = while_ahead(&mut world, &mut |world| world.accept(&bob, &chat).unwrap());
        assert_eq!(time_of(&mut world, &alice, &chat, TimelineNote::ChatStarted), now);
        world.pass(MINUTE);
        alice.network.name_cause(blocked());
        let now = while_ahead(&mut world, &mut |world| take_out(world, &alice, &chat));
        assert_eq!(time_of(&mut world, &alice, &chat, TimelineNote::ServerBlocked), now);
    }
}

#[test]
fn a_chat_that_goes_on_is_not_over() {
    let (mut world, mut alice, bob, chat) = talking();
    world.pass(MINUTE);
    world.send(&alice, &chat, "one").unwrap();
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    let mut all = said(&[("bob", "ChatStarted"), ("alice", "one"), ("bob", "PeerLeft")]);
    assert_eq!(shown(&mut world, &alice, &chat), all);
    world.restart(&mut alice);
    let backup = world.backup(&alice);

    // Another client can do this.
    world.pass(MINUTE);
    let (hers, his, room, peer) = (alice.client(), bob.client(), room_of(&chat), bob.user.clone());
    world.call(async move {
        hers.invite(&room, &peer).await.unwrap();
        his.join(&room).await.unwrap();
    });
    world.sync(&alice);
    all.pop();
    assert_eq!(shown(&mut world, &alice, &chat), all);
    world.send(&alice, &chat, "two").unwrap();
    all.extend(said(&[("alice", "two")]));
    assert_eq!(shown(&mut world, &alice, &chat), all);
    // Whatever a backup says that was written while it was over.
    world.import(&mut alice, &backup, ImportSource::File);
    assert_eq!(shown(&mut world, &alice, &chat), all);
    world.pass(MINUTE);
    let (his, room) = (bob.client(), room_of(&chat));
    world.call(async move { his.leave(&room).await.unwrap() });
    world.sync(&alice);
    all.extend(said(&[("bob", "PeerLeft")]));
    assert_eq!(shown(&mut world, &alice, &chat), all);
}

#[test]
fn the_chat_says_when_the_own_server_ended_it() {
    for was_accepted in [true, false] {
        let mut world = World::new();
        let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = if was_accepted {
            world.chat(&alice, &bob)
        } else {
            world.request(&alice, &bob)
        };
        for phone in [&alice, &bob] {
            phone.network.name_cause(blocked());
        }
        take_out(&mut world, &alice, &chat);
        world.sync(&alice);
        let (state, lines) = if was_accepted {
            let lines = said(&[("bob", "ChatStarted"), ("alice", "ServerBlocked")]);
            (ChatState::PeerLeft, lines)
        } else {
            (ChatState::Declined, said(&[]))
        };
        for _ in 0..2 {
            let view = alice.view(&chat).unwrap();
            assert_eq!((view.state, view.server_blocked), (state, true));
            assert_eq!(shown(&mut world, &alice, &chat), lines);
            world.restart(&mut alice);
        }

        // For Bob it is she who left, whatever her server says about it.
        if was_accepted {
            world.sync(&bob);
            let view = bob.view(&chat).unwrap();
            assert_eq!((view.state, view.server_blocked), (ChatState::PeerLeft, false));
            let lines = said(&[("bob", "ChatStarted"), ("alice", "PeerLeft")]);
            assert_eq!(shown(&mut world, &bob, &chat), lines);
        }
    }
}

#[test]
fn a_peer_cannot_blame_the_own_server() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // Bob's account may take her out of the room, as he created it.
    let chat = world.chat(&bob, &alice);
    alice.network.name_cause(blocked());
    let (his, room, user) = (bob.client(), room_of(&chat), alice.user.clone());
    world.call(async move { his.kick(&room, &user, None).await.unwrap() });
    world.sync(&alice);
    let view = alice.view(&chat).unwrap();
    assert_eq!((view.state, view.server_blocked), (ChatState::PeerLeft, false));
    let lines = said(&[("alice", "ChatStarted"), ("bob", "PeerLeft")]);
    assert_eq!(shown(&mut world, &alice, &chat), lines);
}

#[test]
fn a_chat_that_the_own_server_ended_can_go_on() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.name_cause(blocked());
    take_out(&mut world, &alice, &chat);
    world.sync(&alice);
    assert!(alice.view(&chat).unwrap().server_blocked);
    // The operator thinks better of it, and she joins again with another
    // client, which kept the room.
    let (server, hers, room) = (world.server.clone(), alice.user.clone(), room_of(&chat));
    server.force_join(&room, &hers).unwrap();
    world.sync(&alice);
    let view = alice.view(&chat).unwrap();
    assert_eq!((view.state, view.server_blocked), (ChatState::Active, false));
    world.pass(MINUTE);
    world.sync(&bob);
    world.send(&bob, &chat, "Are you back?").unwrap();
    world.sync(&alice);
    let all = said(&[("bob", "ChatStarted"), ("bob", "Are you back?")]);
    assert_eq!(shown(&mut world, &alice, &chat), all);
    // This phone hears of both at once.
    take_out(&mut world, &alice, &chat);
    server.force_join(&room, &hers).unwrap();
    world.sync(&alice);
    let view = alice.view(&chat).unwrap();
    assert_eq!((view.state, view.server_blocked), (ChatState::Active, false));
    assert_eq!(shown(&mut world, &alice, &chat), all);
    // This time it is Bob.
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    let view = alice.view(&chat).unwrap();
    assert_eq!((view.state, view.server_blocked), (ChatState::PeerLeft, false));
}

#[test]
fn a_message_that_shows_that_he_had_accepted_does_not_hide_who_ended_it() {
    for server_blocked in [true, false] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        // The clock of her phone is not what the lines go by.
        world.set_clock(&alice, 120);
        let chat = world.request(&alice, &bob);
        world.accept(&bob, &chat).unwrap();
        world.send(&bob, &chat, "Hi!").unwrap();
        if server_blocked {
            take_out(&mut world, &alice, &chat);
            alice.network.name_cause(blocked());
        } else {
            world.delete(&bob, &chat).unwrap();
        }
        alice.network.hold_keys();
        world.sync(&alice);
        let view = alice.view(&chat).unwrap();
        assert_eq!((view.state, view.server_blocked), (ChatState::Declined, server_blocked));
        alice.network.bring_keys();
        world.pass(HOUR);
        let view = alice.view(&chat).unwrap();
        assert_eq!((view.state, view.server_blocked), (ChatState::PeerLeft, server_blocked));
        let (over, by) = match server_blocked {
            true => (TimelineNote::ServerBlocked, "alice"),
            false => (TimelineNote::PeerLeft, "bob"),
        };
        let lines = [("bob", "ChatStarted"), ("bob", "Hi!"), (by, &format!("{over:?}"))];
        assert_eq!(shown(&mut world, &alice, &chat), said(&lines));
        assert!(time_of(&mut world, &alice, &chat, over) <= world.clock.now());
    }
}

#[test]
fn the_chat_says_from_where_on_it_goes_to_a_new_identity() {
    let (mut world, alice, bob, chat) = talking();
    // Her server knows better what time it is.
    world.set_clock(&alice, 60);
    world.pass(MINUTE);
    world.send(&alice, &chat, "one").unwrap();
    world.sync_all(&[&bob, &alice]);
    world.server.replace_identity(&bob.user).unwrap();
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    let mut all = said(&[("bob", "ChatStarted"), ("alice", "one")]);
    assert_eq!(shown(&mut world, &alice, &chat), all);

    world.pass(MINUTE);
    let confirmed = world.clock.now();
    world.confirm(&alice, &bob.user);
    world.send(&alice, &chat, "two").unwrap();
    all.extend(said(&[("alice", "PeerConfirmed"), ("alice", "two")]));
    assert_eq!(shown(&mut world, &alice, &chat), all);
    assert_eq!(
        time_of(&mut world, &alice, &chat, TimelineNote::PeerConfirmed),
        confirmed
    );
    // The identity is not new to her when she sees it in person.
    world.verify(&alice, &bob);
    assert_eq!(shown(&mut world, &alice, &chat), all);

    // Nothing goes out any more once the chat is over.
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    all.extend(said(&[("bob", "PeerLeft")]));
    world.server.replace_identity(&bob.user).unwrap();
    world.check_elsewhere(&alice, &bob.user);
    world.confirm(&alice, &bob.user);
    assert_eq!(shown(&mut world, &alice, &chat), all);

    // And no message has gone out before it started.
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.server.replace_identity(&bob.user).unwrap();
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    world.confirm(&alice, &bob.user);
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
    assert_eq!(shown(&mut world, &alice, &chat), []);
}

#[test]
fn nobody_else_writes_a_line() {
    let (mut world, alice, bob, chat) = talking();
    // Bob uses another app.
    let mut content = message("one", 1);
    content["org.usir.note"] = json!({ "type": "peer_confirmed" });
    world.write(&bob.client(), &chat, &alice.user, MSG, content);
    world.sync(&alice);
    let one = world.archived(&alice, &chat).pop().expect("the message");
    assert_eq!(body_of(&one), "one");
    assert_eq!(one.content.get("org.usir.note"), None);
}

#[test]
fn however_many_lines_are_behind_it_the_latest_message_shows() {
    let (mut world, alice, bob, chat) = talking();
    world.pass(MINUTE);
    world.send(&alice, &chat, "one").unwrap();
    for _ in 0..20 {
        world.server.replace_identity(&bob.user).unwrap();
        alice.identity.devices_changed(&bob.user);
        world.run();
        world.confirm(&alice, &bob.user);
    }
    assert_eq!(shown(&mut world, &alice, &chat).len(), 22);
    let row = alice.list().pop().expect("the chat");
    assert_eq!(body_of(&row.latest.expect("a message").message), "one");
}

#[test]
fn a_line_is_no_message() {
    let (mut world, alice, bob, chat) = talking();
    let line = world.timeline(&bob, &chat).pop().expect("the line");
    assert_eq!(
        (line.note(), &line.sender),
        (Some(TimelineNote::ChatStarted), &bob.user)
    );
    let error = world.recall(&bob, &chat, &line.id).unwrap_err();
    assert_eq!(error.code, codes::NOT_FOUND);
    assert_eq!(shown(&mut world, &bob, &chat), said(&[("bob", "ChatStarted")]));

    // Neither the preview nor the number of unread messages goes by it.
    let latest = |phone: &Phone| {
        let row = phone.list().pop().expect("the chat");
        row.latest.map(|latest| body_of(&latest.message))
    };
    assert_eq!(latest(&alice), None);
    assert_eq!(world.unread(&alice, &chat), 0);
    world.send(&bob, &chat, "Hello").unwrap();
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    let all = said(&[("bob", "ChatStarted"), ("bob", "Hello"), ("bob", "PeerLeft")]);
    assert_eq!(shown(&mut world, &alice, &chat), all);
    assert_eq!(latest(&alice).as_deref(), Some("Hello"));
    assert_eq!(world.unread(&alice, &chat), 1);
}

/// Alice wrote three messages that are new to Bob, a second apart.
fn three_new_ones() -> (World, Phone, Phone, ConversationId, [MessageId; 3]) {
    let (mut world, alice, bob, chat) = talking();
    let ids = ["one", "two", "three"].map(|text| {
        world.pass(SECOND);
        world.send(&alice, &chat, text).unwrap()
    });
    world.sync(&bob);
    assert_eq!(world.unread(&bob, &chat), 3);
    (world, alice, bob, chat, ids)
}

#[test]
fn what_comes_after_the_last_message_that_was_seen_stays_unread() {
    let (mut world, _alice, mut bob, chat, ids) = three_new_ones();
    let own = world.send(&bob, &chat, "Hi!").unwrap();
    assert_eq!(world.unread(&bob, &chat), 3);
    world.mark_read_to(&bob, &chat, &ids[1]).unwrap();
    assert_eq!(world.unread(&bob, &chat), 1);
    // Who scrolls back has read what was read before.
    let mut changes = bob.disk.changes();
    world.mark_read_to(&bob, &chat, &ids[0]).unwrap();
    assert_eq!(world.unread(&bob, &chat), 1);
    assert_eq!(changes.next().now_or_never(), None, "nothing is written");
    let unknown = world.mark_read_to(&bob, &chat, &MessageId::new("unknown"));
    assert_eq!(unknown.unwrap_err().code, codes::NOT_FOUND);
    world.restart(&mut bob);
    assert_eq!(world.unread(&bob, &chat), 1);
    world.mark_read_to(&bob, &chat, &own).unwrap();
    assert_eq!(world.unread(&bob, &chat), 0);
}

/// Nobody works for an account whose login is over, but what is on the phone
/// can still be read.
#[test]
fn what_was_seen_after_the_login_is_not_unread() {
    let (mut world, _alice, mut bob, chat, ids) = three_new_ones();
    world.close(&mut bob);
    let mut changes = bob.disk.changes();
    let mark = |last: &MessageId| {
        let marked = view::mark_read(&*bob.disk, &chat, last).now_or_never();
        marked.expect("nothing to wait for")
    };
    for (last, unread, is_written) in [(&ids[1], 1, true), (&ids[0], 1, false), (&ids[2], 0, true)] {
        mark(last).unwrap();
        assert_eq!(world.unread(&bob, &chat), unread);
        assert_eq!(changes.next().now_or_never().is_some(), is_written);
    }
    assert_eq!(mark(&MessageId::new("unknown")).unwrap_err().code, codes::NOT_FOUND);
}

#[test]
fn unread_messages_count_however_many_there_are() {
    let (mut world, alice, bob, chat) = talking();
    let now = world.clock.now();
    let record = |number: u32| MessageRecord {
        conversation: chat.clone(),
        id: MessageId::new(format!("{number:03}")),
        // Every tenth is his own.
        sender: if number.is_multiple_of(10) { &bob } else { &alice }.user.clone(),
        timestamp: now.saturating_add(number * SECOND),
        event_id: None,
        content: json!({ "msgtype": "m.text", "body": "Hello" }),
    };
    // One is as old as the one before it.
    let twin = MessageRecord {
        id: MessageId::new("301b"),
        ..record(301)
    };
    let there = (1..=400).map(record).chain([twin]);
    let mut there: Vec<_> = there.map(Mutation::InsertMessage).collect();
    there.push(Mutation::SetUnread {
        conversation: chat.clone(),
        count: 361,
    });
    let disk = bob.disk.clone();
    world.call(async move { disk.commit(there).await.unwrap() });
    for (last, unread) in [(30, 334), (200, 181), (201, 180), (301, 90), (400, 0)] {
        let last = MessageId::new(format!("{last:03}"));
        world.mark_read_to(&bob, &chat, &last).unwrap();
        assert_eq!(world.unread(&bob, &chat), unread, "after {last}");
    }
}

#[test]
fn what_was_taken_back_is_not_unread() {
    let (mut world, alice, bob, chat, ids) = three_new_ones();
    world.mark_read_to(&bob, &chat, &ids[0]).unwrap();
    // The first one is not among the two.
    for (id, unread) in [(&ids[0], 2), (&ids[2], 1), (&ids[2], 1), (&ids[1], 0)] {
        world.recall(&alice, &chat, id).unwrap();
        world.sync(&bob);
        assert_eq!(world.unread(&bob, &chat), unread);
    }
    // One that he has not seen, before others of which he has read none.
    let (mut world, alice, bob, chat, ids) = three_new_ones();
    world.recall(&alice, &chat, &ids[1]).unwrap();
    world.sync(&bob);
    assert_eq!(world.unread(&bob, &chat), 2);
    world.mark_read_to(&bob, &chat, &ids[1]).unwrap();
    assert_eq!(world.unread(&bob, &chat), 1, "the last one");
}

/// Alice has no network. What she writes comes in front of what Bob writes and
/// sees meanwhile.
#[test]
fn what_comes_in_front_of_the_last_message_that_was_seen_is_unread() {
    let (mut world, alice, mut bob, chat, ids) = three_new_ones();
    world.set_online(&alice, false);
    let late = ["four", "five", "six"].map(|text| {
        world.pass(SECOND);
        world.send(&alice, &chat, text).unwrap()
    });
    world.pass(SECOND);
    let own = world.send(&bob, &chat, "Are you there?").unwrap();
    world.mark_read_to(&bob, &chat, &own).unwrap();
    world.set_online(&alice, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.unread(&bob, &chat), 3);

    // He had read the first one.
    for (id, unread) in [(&ids[0], 3), (&late[1], 2), (&late[1], 2)] {
        world.recall(&alice, &chat, id).unwrap();
        world.sync(&bob);
        assert_eq!(world.unread(&bob, &chat), unread);
    }
    world.restart(&mut bob);
    world.mark_read_to(&bob, &chat, &ids[2]).unwrap();
    assert_eq!(world.unread(&bob, &chat), 2);
    world.mark_read_to(&bob, &chat, &late[0]).unwrap();
    assert_eq!(world.unread(&bob, &chat), 1);
    world.close(&mut bob);
    let marked = view::mark_read(&*bob.disk, &chat, &own).now_or_never();
    marked.expect("nothing to wait for").unwrap();
    assert_eq!(world.unread(&bob, &chat), 0);
}

#[test]
fn a_recall_lowers_the_number_of_unread_messages_once() {
    let (mut world, alice, bob, chat, ids) = three_new_ones();
    world.pass(SECOND);
    let his = world.send(&bob, &chat, "Hi!").unwrap();
    let clock = world.clock.now();
    // Alice uses another app, which takes the same message back twice, and
    // also one that is not hers.
    for (message, seq) in [(&ids[2], 1), (&ids[2], 2), (&his, 3)] {
        let recall = json!({
            "v": 1,
            "room_id": room_of(&chat),
            "message_id": message,
            "seq": seq,
            "epoch": 1,
            "clock": clock,
        });
        world.send_to_devices(&alice.client(), &bob.user, RECALL, recall);
        world.sync(&bob);
        assert_eq!(world.unread(&bob, &chat), 2, "{message}");
    }
    let recalled = |record: &MessageRecord| record.recalled_by().is_some();
    let taken_back = world.archived(&bob, &chat).into_iter().filter(recalled);
    assert_eq!(taken_back.map(|record| record.id).collect::<Vec<_>>(), [ids[2].clone()]);
}

#[test]
fn a_message_that_the_phone_could_not_store_stays_unread() {
    let (mut world, alice, bob, chat, ids) = three_new_ones();
    bob.disk.set_full(true);
    world.send(&alice, &chat, "four").unwrap();
    world.sync(&bob);
    let error = world.mark_read_to(&bob, &chat, &ids[2]).unwrap_err();
    assert_eq!(error.code, codes::INTERNAL);
    bob.disk.set_full(false);
    world.pass(MINUTE);
    assert_eq!(world.unread(&bob, &chat), 4);
    world.mark_read_to(&bob, &chat, &ids[2]).unwrap();
    assert_eq!(world.unread(&bob, &chat), 1);
}
