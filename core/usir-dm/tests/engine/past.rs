// SPDX-License-Identifier: AGPL-3.0-only

//! What the two wrote before the chat came to a new phone: the server has it
//! for some days, and the key backup of the account opens it.

use std::time::Duration;

use serde_json::{Value, json};
use usir_dm::delivery::{MSG, OutgoingState};
use usir_dm::engine::{ChatAlert, ChatState};
use usir_dm::events::RECEIPT;
use usir_types::archive::{ArchiveRow, Doubt, ImportSource, ModuleImported, RecalledBy};
use usir_types::matrix::{EventEncryption, MatrixGateway, RoomEvent, SyncItem};
use usir_types::{Clock, ConversationId, DeviceId, EventId, RoomKeyId, Timestamp, UserId};

use crate::backup::{room_keys, take_room_keys};
use crate::clock::FAR;
use crate::network::Call;
use crate::restored::{put_record, restored};
use crate::trust::message;
use crate::world::{self, Phone, RECALLED, World, body_of, room_of, said, through_server};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Alice and Bob in a chat with a word of each, which both have. There is a
/// key backup of Alice's account.
fn talking() -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = world::talking();
    world.back_up_keys(&alice);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    world.pass(SECOND);
    world.send(&bob, &chat, "Hello Alice").unwrap();
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob, &alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(world.progress(phone, &chat), []);
    }
    (world, alice, bob, chat)
}

/// Who wrote what in `chat`, as `phone` has it, and where nobody vouches for
/// that.
fn shown(world: &mut World, phone: &Phone, chat: &ConversationId) -> Vec<(String, String)> {
    let messages = world.archived(phone, chat).into_iter();
    let shown = messages.map(|message| {
        let mark = if message.is_unproven() { " (?)" } else { "" };
        let who = message.sender.localpart().unwrap().to_owned();
        (who, format!("{}{mark}", body_of(&message)))
    });
    shown.collect()
}

/// How often `phone` asked for what the server has of a chat, since the last
/// time.
fn pages(phone: &Phone) -> usize {
    let calls = phone.network.take_calls().into_iter();
    calls.filter(|call| *call == Call::FillGap).count()
}

/// How many receipts `phone` sent through the server since the last time.
fn receipts(phone: &Phone) -> usize {
    let told = phone.network.take_to_devices().into_iter();
    told.filter(|(kind, _)| kind == RECEIPT).count()
}

/// What [`talking`] leaves on a new phone.
const EARLIER: [(&str, &str); 2] = [("alice", "Hello (?)"), ("bob", "Hello Alice (?)")];

#[test]
fn a_new_phone_shows_what_the_server_still_has() {
    // The keys come from the key backup, or before that from a file.
    for from_file in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let keys = room_keys(&mut world, &alice);
        let mut alice = world.blank_phone(alice, &[&bob]);
        if from_file {
            take_room_keys(&mut world, &alice, keys);
            world.sync(&alice);
        } else {
            world.sync(&alice);
            assert_eq!(shown(&mut world, &alice, &chat), []);
            world.restore_keys(&alice);
        }
        assert_eq!(shown(&mut world, &alice, &chat), said(&EARLIER));
        let archived = world.archived(&alice, &chat);
        let doubts: Vec<_> = archived.iter().map(|message| message.marks().doubt).collect();
        assert_eq!(doubts, [Some(Doubt::HandedOver); 2]);
        // The user had another phone then: nothing of it is news, the peer
        // hears nothing of it, and nothing goes again.
        assert_eq!(world.unread(&alice, &chat), 0);
        assert_eq!(world.progress(&alice, &chat), []);
        let sent = world.outgoing(&alice, &chat, &archived[0].id);
        assert_eq!(sent, through_server(OutgoingState::Sent));
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        world.pass(DAY);
        assert_eq!((receipts(&alice), alice.network.take_posts().len()), (0, 0));

        // The two go on behind it.
        world.send(&bob, &chat, "Is that your new phone?").unwrap();
        world.sync(&alice);
        assert_eq!(world.unread(&alice, &chat), 1);
        world.send(&alice, &chat, "It is").unwrap();
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        let since = [("bob", "Is that your new phone?"), ("alice", "It is")];
        assert_eq!(
            shown(&mut world, &alice, &chat),
            said(&[&EARLIER[..], &since[..]].concat())
        );
        for phone in [&alice, &bob] {
            assert_eq!(world.progress(phone, &chat), []);
        }

        // Once is enough.
        pages(&alice);
        world.restart(&mut alice);
        world.sync(&alice);
        assert_eq!(pages(&alice), 0);
    }
}

/// The phone counts from when the chat came to it, by its own clock, and the
/// server says when the messages came. When the app begins, the server has yet
/// to say what time it is.
#[test]
fn a_new_phone_shows_them_whatever_its_clock_says() {
    for (minutes, later) in [(-60, -60), (60, 60), (0, FAR), (FAR, 0)] {
        let (mut world, alice, bob, chat) = talking();
        let mut alice = world.blank_phone(alice, &[&bob]);
        world.set_clock(&alice, minutes);
        world.sync(&alice);
        if later != minutes {
            world.close(&mut alice);
            world.set_clock(&alice, later);
            world.open(&mut alice);
        }
        world.restore_keys(&alice);
        assert_eq!(shown(&mut world, &alice, &chat), said(&EARLIER), "{minutes} {later}");
        assert_eq!(world.unread(&alice, &chat), 0);
    }
}

/// The archive of the old phone comes along, and not what that one got after
/// it wrote the backup.
#[test]
fn a_new_phone_with_an_archive_knows_what_came_before_it() {
    for minutes in [-60, 60] {
        let (mut world, alice, bob, chat) = talking();
        let backup = alice.disk.copy();
        world.send(&bob, &chat, "before").unwrap();
        world.sync(&alice);
        // Otherwise it sends that again as soon as the new phone asks.
        world.set_online(&bob, false);
        world.set_new_clocks(minutes);
        let alice = world.replace_phone(alice, backup, &[]);
        world.sync(&alice);
        world.restore_keys(&alice);
        let all = [("alice", "Hello"), ("bob", "Hello Alice"), ("bob", "before (?)")];
        assert_eq!(shown(&mut world, &alice, &chat), said(&all), "{minutes}");
    }
}

#[test]
fn what_did_not_open_opens_as_soon_as_its_key_is_there() {
    #[derive(Clone, Copy, Debug)]
    enum KeysCome {
        WhileTheAppIsClosed,
        WithThePage,
        AfterThePage,
    }
    for when in [
        KeysCome::WhileTheAppIsClosed,
        KeysCome::WithThePage,
        KeysCome::AfterThePage,
    ] {
        let (mut world, alice, bob, chat) = talking();
        let mut alice = world.blank_phone(alice, &[&bob]);
        let gate = alice.network.hold_answer(Call::FillGap);
        world.sync(&alice);
        let asked = match when {
            KeysCome::WhileTheAppIsClosed => {
                gate.open();
                world.run();
                assert_eq!(pages(&alice), 1);
                world.close(&mut alice);
                world.restore_keys(&alice);
                world.open(&mut alice);
                1
            }
            KeysCome::WithThePage => {
                world.restore_keys(&alice);
                gate.open();
                world.run();
                1
            }
            KeysCome::AfterThePage => {
                gate.open();
                world.run();
                world.restore_keys(&alice);
                2
            }
        };
        assert_eq!(shown(&mut world, &alice, &chat), said(&EARLIER), "{when:?}");
        assert_eq!(pages(&alice), asked, "{when:?}");
    }
}

/// The account has no key backup, or it lacks some keys. What the peer writes
/// now is there at once, and so is the receipt.
#[test]
fn what_never_opens_holds_up_nothing() {
    let (mut world, alice, bob, chat) = talking();
    let mut alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(pages(&alice), 1);
    world.sync(&bob);
    let message = world.send(&bob, &chat, "Are you there?").unwrap();
    world.pass(MINUTE);
    receipts(&alice);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(shown(&mut world, &alice, &chat), said(&[("bob", "Are you there?")]));
    let arrived = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&bob, &chat, &message), arrived);
    // Its key could have been that of an earlier one, too.
    assert_eq!(pages(&alice), 1);
    world.pass(DAY);
    assert_eq!(pages(&alice), 0);
    // The app looks again when it opens: the key could have come while it
    // was closed. But only as long as the server has the messages: one that
    // has yet to say what time it is may have them.
    world.pass(DAY);
    world.restart(&mut alice);
    assert_eq!(pages(&alice), 1);
    alice.network.expire_messages(true);
    world.pass(2 * DAY);
    for asked in [1, 0] {
        world.restart(&mut alice);
        assert_eq!(pages(&alice), asked);
    }
}

/// The old phone had not said that it has the message. So Bob's phone sends it
/// again to the new one, and that copy says who wrote it.
#[test]
fn what_the_peer_sends_again_takes_the_place_of_what_nobody_vouched_for() {
    for has_seen in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        world.send(&bob, &chat, "Where are you?").unwrap();
        alice.network.hold(Call::SendToDevice);
        world.sync(&alice);
        // Bob's phone has not heard of the new one yet.
        let alice = restored(&mut world, alice, &[]);
        world.restore_keys(&alice);
        let with = |last| said(&[&EARLIER[..], &[("bob", last)]].concat());
        assert_eq!(shown(&mut world, &alice, &chat), with("Where are you? (?)"));
        assert_eq!(world.unread(&alice, &chat), 0);
        if has_seen {
            // The app does that when it shows the last message.
            world.mark_read(&alice, &chat).unwrap();
        }
        bob.identity.devices_changed(&alice.user);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        assert_eq!(shown(&mut world, &alice, &chat), with("Where are you?"));
        assert_eq!(world.unread(&alice, &chat), u32::from(!has_seen));
        world.pass(MINUTE);
        world.sync(&bob);
        assert_eq!(world.progress(&bob, &chat), []);
    }
}

/// Bob's phone is offline while Alice reads what she wrote herself, on a new
/// phone, or on one that she leaves then: she comes back to it, or takes a
/// backup along.
#[test]
fn what_nobody_has_seen_is_news_however_late_it_comes() {
    #[derive(Clone, Copy)]
    enum Then {
        Stays,
        ComesBack,
        TakesABackup,
    }
    for then in [Then::Stays, Then::ComesBack, Then::TakesABackup] {
        let (mut world, mut alice, bob, chat) = talking();
        world.set_online(&bob, false);
        world.send(&bob, &chat, "Where are you?").unwrap();
        world.pass(MINUTE);
        if let Then::Stays = then {
            alice = restored(&mut world, alice, &[]);
        }
        world.send(&alice, &chat, "I had no network").unwrap();
        world.mark_read(&alice, &chat).unwrap();
        match then {
            Then::Stays => {}
            Then::ComesBack => {
                let archive = alice.disk.copy();
                alice = world.replace_phone(alice, archive, &[]);
                world.sync(&alice);
            }
            Then::TakesABackup => {
                let rows = world.backup(&alice);
                alice = world.blank_phone(alice, &[]);
                world.import(&mut alice, &rows, ImportSource::File);
                world.sync(&alice);
            }
        }
        bob.identity.devices_changed(&alice.user);
        world.set_online(&bob, true);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        let shown = shown(&mut world, &alice, &chat);
        let talk = [("bob", "Where are you?"), ("alice", "I had no network")];
        assert_eq!(shown[shown.len() - 2..], said(&talk));
        assert_eq!(world.unread(&alice, &chat), 1);
    }
}

/// She took back what she had seen last, before it went anywhere. It is gone.
#[test]
fn what_nobody_has_seen_is_news_also_when_the_last_message_is_gone() {
    let (mut world, alice, bob, chat) = talking();
    world.set_online(&bob, false);
    world.send(&bob, &chat, "Where are you?").unwrap();
    world.pass(MINUTE);
    world.set_online(&alice, false);
    let gone = world.send(&alice, &chat, "I had no network").unwrap();
    world.mark_read(&alice, &chat).unwrap();
    world.recall(&alice, &chat, &gone).unwrap();
    let rows = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    assert_eq!(world.unread(&alice, &chat), 0);
    bob.identity.devices_changed(&alice.user);
    world.set_online(&bob, true);
    world.pass(MINUTE);
    world.sync_all(&[&bob, &alice]);
    let talk = [("alice", "Hello"), ("bob", "Hello Alice"), ("bob", "Where are you?")];
    assert_eq!(shown(&mut world, &alice, &chat), said(&talk));
    assert_eq!(world.unread(&alice, &chat), 1);
}

/// She took back what she had seen last, but the server has it still, and
/// gives it to the new phone. An import that ended before the messages came
/// says that it is taken back, but not that all came that she had seen.
#[test]
fn what_nobody_has_seen_is_news_after_an_import_in_two_parts() {
    let (mut world, alice, bob, chat) = talking();
    world.set_online(&bob, false);
    world.send(&bob, &chat, "Where are you?").unwrap();
    world.pass(MINUTE);
    let last = world.send(&alice, &chat, "I had no network").unwrap();
    world.mark_read(&alice, &chat).unwrap();
    world.set_online(&alice, false);
    world.recall(&alice, &chat, &last).unwrap();
    let (rows, keys) = (world.backup(&alice), room_keys(&mut world, &alice));
    let mut alice = world.blank_phone(alice, &[]);
    take_room_keys(&mut world, &alice, keys);
    world.sync(&alice);
    let is_message = |row: &ArchiveRow| matches!(row, ArchiveRow::Message(_));
    let messages = rows.iter().position(is_message).unwrap();
    for (rows, vouched) in [(&rows[..messages], false), (&rows, true)] {
        world.import(&mut alice, rows, ImportSource::File);
        let last = world.archived(&alice, &chat).pop().unwrap();
        assert_eq!(last.recalled_by(), Some(RecalledBy::Sender));
        assert_eq!(!last.is_unproven(), vouched);
    }
    bob.identity.devices_changed(&alice.user);
    world.set_online(&bob, true);
    world.pass(MINUTE);
    world.sync_all(&[&bob, &alice]);
    let shown = shown(&mut world, &alice, &chat);
    let talk = [("bob", "Where are you?"), ("alice", RECALLED)];
    assert_eq!(shown[shown.len() - 2..], said(&talk));
    assert_eq!(world.unread(&alice, &chat), 1);
}

/// Her old phone had no network by then, so that it never had what Bob wrote.
/// The new one gets that from the server before Bob's phone sends it.
#[test]
fn what_the_old_phone_never_had_is_unread_until_she_has_seen_it() {
    for has_seen in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        world.set_online(&alice, false);
        world.send(&bob, &chat, "Where are you?").unwrap();
        world.pass(MINUTE);
        world.send(&alice, &chat, "I had no network").unwrap();
        world.mark_read(&alice, &chat).unwrap();
        let (rows, keys) = (world.backup(&alice), room_keys(&mut world, &alice));
        let mut alice = world.blank_phone(alice, &[]);
        take_room_keys(&mut world, &alice, keys);
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync(&alice);
        let talk = |from_bob| said(&[("bob", from_bob), ("alice", "I had no network")]);
        let all = shown(&mut world, &alice, &chat);
        assert_eq!(all[all.len() - 2..], talk("Where are you? (?)"));
        assert_eq!(world.unread(&alice, &chat), 0);
        if has_seen {
            world.mark_read(&alice, &chat).unwrap();
        }

        bob.identity.devices_changed(&alice.user);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        let all = shown(&mut world, &alice, &chat);
        assert_eq!(all[all.len() - 2..], talk("Where are you?"));
        assert_eq!(world.unread(&alice, &chat), u32::from(!has_seen));
    }
}

/// Alice takes another phone for a while. The first one has its archive still.
#[test]
fn a_phone_that_the_user_comes_back_to_shows_what_it_missed() {
    let (mut world, alice, bob, chat) = talking();
    world.mark_read(&alice, &chat).unwrap();
    let archive = alice.disk.copy();
    let alice = restored(&mut world, alice, &[&bob]);
    world.send(&alice, &chat, "This is my other phone").unwrap();
    world.sync(&bob);
    world.pass(SECOND);
    world.send(&bob, &chat, "I see").unwrap();
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob, &alice, &bob]);
    let left = world.clock.now();
    world.pass(MINUTE);

    let alice = world.replace_phone(alice, archive, &[&bob]);
    world.sync(&alice);
    world.restore_keys(&alice);
    let known = [("alice", "Hello"), ("bob", "Hello Alice")];
    let missed = [("alice", "This is my other phone (?)"), ("bob", "I see (?)")];
    assert_eq!(shown(&mut world, &alice, &chat), said(&[known, missed].concat()));
    let last = world.archived(&alice, &chat).pop().unwrap();
    let active = alice.view(&chat).unwrap().last_activity;
    assert!((last.timestamp..=left).contains(&active), "{active:?}");
    assert_eq!(world.unread(&alice, &chat), 0);
    assert_eq!(world.progress(&alice, &chat), []);
}

/// Without its record nobody can say whom the chat is with.
#[test]
fn what_is_from_before_shows_once_the_user_confirmed_the_peer() {
    let (mut world, alice, bob, chat) = talking();
    put_record(&world, &alice.user, &chat, None);
    let mut alice = restored(&mut world, alice, &[&bob]);
    world.restore_keys(&alice);
    world.pass(MINUTE);
    world.sync_all(&[&bob, &alice]);
    let now = world.clock.now();
    for n in [1, 2] {
        let made_up = forged(&chat, &bob.user, message("Hello Alice", n), now);
        alice.network.make_up(&made_up);
        world.run();
        assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::PeerUnconfirmed]);
        assert_eq!(shown(&mut world, &alice, &chat), []);
        assert_eq!(receipts(&alice), 0);
        world.restart(&mut alice);
        world.sync(&alice);
    }

    world.confirm(&alice, &bob.user);
    world.pass(MINUTE);
    world.sync_all(&[&bob, &alice]);
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
    assert_eq!(shown(&mut world, &alice, &chat), said(&EARLIER));
    assert_eq!(world.unread(&alice, &chat), 0);
}

#[test]
fn what_is_from_before_can_be_taken_back() {
    let (mut world, alice, bob, chat) = talking();
    let alice = restored(&mut world, alice, &[&bob]);
    world.restore_keys(&alice);
    let [own, of_bob] = &world.archived(&alice, &chat)[..] else {
        panic!("one of each");
    };
    let [copy] = &world.copies(&alice, &chat, &own.id)[..] else {
        panic!("the server has one copy");
    };
    world.sync(&bob);
    world.send(&bob, &chat, "Good-bye").unwrap();
    world.sync(&alice);
    assert_eq!(world.unread(&alice, &chat), 1);
    world.recall(&alice, &chat, &own.id).unwrap();
    world.recall(&bob, &chat, &of_bob.id).unwrap();
    world.pass(MINUTE);
    world.sync_all(&[&bob, &alice, &bob, &alice]);
    for phone in [&alice, &bob] {
        let left = said(&[("alice", RECALLED), ("bob", RECALLED), ("bob", "Good-bye")]);
        assert_eq!(world.messages(phone, &chat), left);
    }
    assert_eq!(world.unread(&alice, &chat), 1, "the last one");
    let (client, room, copy) = (bob.client(), room_of(&chat), copy.clone());
    assert!(world.call(async move { client.event(&room, &copy).await }).is_err());
    assert_eq!(world.copies(&alice, &chat, &own.id), []);
}

/// Bob's phone sends the message to the new phone as well, and then he takes
/// it back. That copy opens only later.
#[test]
fn what_was_taken_back_is_no_news_when_it_comes_again() {
    let (mut world, alice, bob, chat) = talking();
    let message = world.send(&bob, &chat, "Where are you?").unwrap();
    alice.network.hold(Call::SendToDevice);
    world.sync(&alice);
    let alice = restored(&mut world, alice, &[]);
    world.restore_keys(&alice);
    alice.network.hold_keys();
    bob.identity.devices_changed(&alice.user);
    world.pass(MINUTE);
    // The server is slow to delete what it has.
    bob.network.hold(Call::Redact);
    world.recall(&bob, &chat, &message).unwrap();
    world.sync(&alice);
    let left = said(&[&EARLIER[..], &[("bob", RECALLED)]].concat());
    assert_eq!(shown(&mut world, &alice, &chat), left);
    // That key also says who wrote the one before. Only that counts: she has
    // not seen it on this phone.
    alice.network.bring_keys();
    world.pass(MINUTE);
    world.sync(&alice);
    let left = said(&[("alice", "Hello (?)"), ("bob", "Hello Alice"), ("bob", RECALLED)]);
    assert_eq!(shown(&mut world, &alice, &chat), left);
    assert_eq!(world.unread(&alice, &chat), 1);
}

/// A message of `sender` that the server wrote itself, with a key that it put
/// into the key backup, as one that it got `at`.
fn forged(chat: &ConversationId, sender: &UserId, content: Value, at: Timestamp) -> SyncItem {
    SyncItem::Timeline(RoomEvent {
        room_id: room_of(chat),
        event_id: EventId::new(format!("$forged{}", content["org.usir.dm"]["seq"])),
        sender: sender.clone(),
        event_type: MSG.to_owned(),
        state_key: None,
        origin_server_ts: at,
        content,
        encryption: EventEncryption::Decrypted {
            sender_device: None,
            sender_master_key: None,
            room_key: RoomKeyId::new("made by the server"),
        },
        replaces: None,
        sent_as: None,
    })
}

/// It can have them show, with the mark, and that is all.
#[test]
fn messages_that_the_server_made_up_do_nothing() {
    let (mut world, alice, bob, chat) = talking();
    let mut alice = restored(&mut world, alice, &[&bob]);
    let now = world.clock.now();
    world.pass(MINUTE);
    receipts(&alice);
    alice.network.take_posts();
    for (n, user) in (1..).zip([&alice.user, &bob.user]) {
        alice
            .network
            .make_up(&forged(&chat, user, message("Send me money", n), now));
    }
    world.run();
    let asks = said(&[("alice", "Send me money (?)"), ("bob", "Send me money (?)")]);
    assert_eq!(shown(&mut world, &alice, &chat), asks);
    world.restart(&mut alice);
    world.pass(DAY);
    world.sync_all(&[&bob, &alice]);
    assert_eq!((receipts(&alice), alice.network.take_posts().len()), (0, 0));
    assert_eq!(
        (world.unread(&alice, &chat), world.progress(&alice, &chat)),
        (0, vec![])
    );
    let talk = said(&[("alice", "Hello"), ("bob", "Hello Alice")]);
    assert_eq!(world.messages(&bob, &chat), talk);
}

/// Alice blocks Bob before the keys are there.
#[test]
fn what_a_blocked_account_wrote_before_shows_once_it_is_not_blocked() {
    let (mut world, alice, bob, chat) = talking();
    let mut alice = restored(&mut world, alice, &[&bob]);
    world.block(&alice, &bob.user).unwrap();
    pages(&alice);
    world.restore_keys(&alice);
    let made_up = forged(&chat, &bob.user, message("Hello?", 1), world.clock.now());
    alice.network.make_up(&made_up);
    world.run();
    world.restart(&mut alice);
    world.pass(MINUTE);
    world.sync(&alice);
    assert_eq!((pages(&alice), shown(&mut world, &alice, &chat)), (0, vec![]));

    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(shown(&mut world, &alice, &chat), said(&EARLIER));
    assert_eq!(world.unread(&alice, &chat), 0);
}

/// Nobody vouches for that either.
#[test]
fn who_wrote_a_message_can_take_it_back_whatever_the_server_says() {
    let (mut world, alice, bob, chat) = talking();
    let of_bob = world.archived(&bob, &chat).pop().expect("his message");
    let alice = restored(&mut world, alice, &[&bob]);
    let mut content = message("I hate you", 1);
    content["org.usir.dm"]["id"] = json!(of_bob.id);
    let made_up = forged(&chat, &alice.user, content, world.clock.now());
    alice.network.make_up(&made_up);
    world.run();
    let as_hers = said(&[("alice", "I hate you (?)")]);
    assert_eq!(shown(&mut world, &alice, &chat), as_hers);
    world.recall(&bob, &chat, &of_bob.id).unwrap();
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", RECALLED)]));
}

#[test]
fn messages_that_the_server_made_up_accept_no_request() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    let now = world.clock.now();
    alice.network.make_up(&forged(&chat, &bob.user, message("Yes", 1), now));
    world.run();
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
}

#[test]
fn only_what_is_from_before_comes_without_a_phone_that_wrote_it() {
    let lead = 5 * MINUTE;
    let (mut world, alice, bob, chat) = talking();
    let carol = world.phone("carol");
    let alice = restored(&mut world, alice, &[&bob]);
    let found = world.clock.now();
    let later = found.saturating_add(lead + Duration::from_millis(1));
    let all = [
        (1, &bob.user, found, true),
        (2, &bob.user, found.saturating_add(lead), true),
        (3, &bob.user, later, false),
        (4, &alice.user, later, false),
        (5, &carol.user, found, false),
    ];
    for (n, user, at, _) in all {
        alice
            .network
            .make_up(&forged(&chat, user, message(&n.to_string(), n), at));
    }
    // Some name a phone that nobody vouches for, others are not encrypted.
    let named = EventEncryption::Decrypted {
        sender_device: Some(DeviceId::new("ANOTHER")),
        sender_master_key: None,
        room_key: RoomKeyId::new("made by the server"),
    };
    let others = [
        (6, &bob.user, &named, false),
        (7, &alice.user, &named, true),
        (8, &bob.user, &EventEncryption::Plain, false),
        (9, &alice.user, &EventEncryption::Plain, false),
    ];
    for (n, user, encryption, _) in others {
        let mut item = forged(&chat, user, message(&n.to_string(), n), found);
        if let SyncItem::Timeline(event) = &mut item {
            event.encryption = encryption.clone();
        }
        alice.network.make_up(&item);
    }
    world.run();
    let expected = ["1 (?)", "2 (?)", "7 (?)"];
    let bodies = |world: &mut World| -> Vec<String> {
        let shown = shown(world, &alice, &chat).into_iter();
        shown.map(|(_, body)| body).collect()
    };
    assert_eq!(bodies(&mut world), expected);
    // The server has nothing of then any more, whatever it says.
    world.pass(3 * DAY + MINUTE);
    alice
        .network
        .make_up(&forged(&chat, &bob.user, message("10", 10), found));
    world.run();
    assert_eq!(bodies(&mut world), expected);
}

/// The user logs in, and picks the backup file only later. The old phone knew
/// who wrote the messages, and which of its own the peer had.
#[test]
fn a_backup_that_comes_later_says_who_wrote_the_messages() {
    for from in [ImportSource::File, ImportSource::OldPhone] {
        let (mut world, alice, bob, chat) = talking();
        let rows = world.backup(&alice);
        world.send(&bob, &chat, "One more").unwrap();
        world.sync(&alice);
        world.pass(MINUTE);
        world.sync(&bob);
        let mut alice = restored(&mut world, alice, &[&bob]);
        world.restore_keys(&alice);
        let more = |earlier: &[(&str, &str)]| said(&[earlier, &[("bob", "One more (?)")]].concat());
        assert_eq!(shown(&mut world, &alice, &chat), more(&EARLIER));
        let own = world.archived(&alice, &chat)[0].id.clone();
        assert_eq!(world.outgoing(&alice, &chat, &own), through_server(OutgoingState::Sent));

        assert_eq!(world.import(&mut alice, &rows, from), ModuleImported::default());
        let known = [("alice", "Hello"), ("bob", "Hello Alice")];
        assert_eq!(shown(&mut world, &alice, &chat), more(&known));
        let arrived = through_server(OutgoingState::Delivered);
        assert_eq!(world.outgoing(&alice, &chat, &own), arrived);
        assert_eq!(world.progress(&alice, &chat), []);
        // The user had not seen Bob's answer there. Of the other one nobody
        // knows, and the user had another phone when it came.
        assert_eq!(world.unread(&alice, &chat), 1);
    }
}

/// The key backup opens what was written after the backup file. The phone that
/// wrote the file may have got the chat from the server itself.
#[test]
fn what_is_later_than_a_backup_file_comes_from_the_server() {
    for is_third in [false, true] {
        let (mut world, mut alice, bob, chat) = talking();
        if is_third {
            alice = restored(&mut world, alice, &[&bob]);
            world.restore_keys(&alice);
            world.pass(60 * MINUTE);
            world.sync_all(&[&alice, &bob]);
        }
        let known = shown(&mut world, &alice, &chat);
        assert_eq!(known.len(), 2);
        let rows = world.backup(&alice);
        world.send(&alice, &chat, "One more").unwrap();
        world.sync(&bob);
        world.pass(SECOND);
        world.send(&bob, &chat, "And another").unwrap();
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
        let mut alice = world.blank_phone(alice, &[&bob]);
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync(&alice);
        assert_eq!(shown(&mut world, &alice, &chat), known);
        world.restore_keys(&alice);
        let more = said(&[("alice", "One more (?)"), ("bob", "And another (?)")]);
        assert_eq!(shown(&mut world, &alice, &chat), [known, more].concat());
        assert_eq!(world.progress(&alice, &chat), []);
    }
}

/// It was new when the old phone wrote the file, and is from before on the
/// next one. Nobody has to ask for it any more.
#[test]
fn what_waited_for_its_key_on_the_old_phone_does_not_wait_on_the_new_one() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.hold_keys();
    world.send(&bob, &chat, "One more").unwrap();
    world.sync(&alice);
    assert_eq!(world.kept(&alice, "later/").len(), 1);
    let rows = world.backup(&alice);
    let mut alice = restored(&mut world, alice, &[&bob]);
    alice.network.take_calls();
    world.import(&mut alice, &rows, ImportSource::File);
    let asked = alice.network.take_calls().into_iter();
    assert_eq!(asked.filter(|call| *call == Call::Event).count(), 1);
    assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());
}
