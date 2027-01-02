// SPDX-License-Identifier: AGPL-3.0-only

//! The direct chats of a backup come into the archive of a phone: a new one,
//! one that has chats of its own by now, or the one that wrote the backup.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::TryStreamExt;
use serde_json::{Value, json};
use usir_dm::delivery::OutgoingState;
use usir_dm::engine::{Block, ChatAlert, ChatState, HIDE_IP, NEVER_SERVER, Progress, Registered, WaitsFor};
use usir_dm::view::{self, ChatRow};
use usir_testkit::matrix::TIMELINE_LIMIT;
use usir_types::archive::{ArchiveRow, ImportSource, MessageRecord, ModuleImported, RecalledBy};
use usir_types::matrix::EventEncryption;
use usir_types::{Archive, ConversationId, CryptoGateway, MatrixGateway, MessageId, RoomId};

use crate::clock::FAR;
use crate::network::Call;
use crate::world::{
    Phone, RECALLED, World, body_of, room_of, said, start, start_with, talking, through_server, waiting,
};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

const FROM_BACKUP: Progress = Progress::Waits(WaitsFor::FromBackup);

/// The room keys that a phone has, which a backup brings as well.
pub fn room_keys(world: &mut World, phone: &Phone) -> Vec<Value> {
    let client = phone.client();
    world.call(async move { client.export_room_keys().await.unwrap().try_collect().await.unwrap() })
}

pub fn take_room_keys(world: &mut World, phone: &Phone, keys: Vec<Value>) {
    let client = phone.client();
    world.call(async move { client.import_room_keys(keys).await.unwrap() });
}

/// How many messages wait for the user, when the phone took everything else.
fn unsent(unsent: u64) -> ModuleImported {
    ModuleImported { skipped: 0, unsent }
}

/// Whom `chat` goes by in the archive of `phone`.
fn registration(world: &mut World, phone: &Phone, chat: &ConversationId) -> Value {
    let (disk, id) = (phone.disk.clone(), chat.clone());
    let record = world.call(async move { disk.conversation(&id).await.unwrap().unwrap() });
    record.data["registration"].clone()
}

/// Whom the chats of `phone` go by, and everything that they show.
fn everything_shown(world: &mut World, phone: &Phone) -> BTreeMap<ConversationId, (Value, Vec<MessageRecord>)> {
    let chats = phone.chats();
    let shown = chats.into_iter().map(|chat| {
        let registration = registration(world, phone, &chat.id);
        (chat.id.clone(), (registration, world.timeline(phone, &chat.id)))
    });
    shown.collect()
}

/// Puts `rows` into the archive of `phone` as they are.
fn archive(world: &mut World, phone: &Phone, rows: Vec<ArchiveRow>) {
    let disk = phone.disk.clone();
    world.call(async move { disk.import(rows).await.unwrap() });
}

#[test]
fn a_backup_file_brings_the_chats_back_as_they_were() {
    let mut world = World::new();
    let alice = world.phone("alice");
    let names = ["bob", "carol", "dave", "erin", "frank", "grace"];
    let [bob, carol, dave, erin, frank, grace] = names.map(|name| world.phone(name));
    let active = world.chat(&alice, &bob);
    world.verify(&alice, &bob);
    world.set_never_server(&alice, &active, Some(false)).unwrap();
    world.set_hide_ip(&alice, &active, Some(true)).unwrap();
    let asked = world.start(&alice, start_with(&carol.user, "May I?")).unwrap();
    let asking = world.request(&dave, &alice);
    let declined = world.request(&alice, &erin);
    world.decline(&erin, &declined).unwrap();
    let left = world.chat(&alice, &frank);
    world.send(&frank, &left, "Bye").unwrap();
    let blocked = world.chat(&alice, &grace);
    world.block(&alice, &grace.user).unwrap();
    world.send(&alice, &active, "Hello").unwrap();
    world.sync(&bob);
    world.send(&bob, &active, "Hello to you").unwrap();
    let others = [&bob, &carol, &dave, &erin, &frank, &grace];
    let all = [&alice, &bob, &carol, &dave, &erin, &frank, &grace];
    world.sync_all(&all);
    world.delete(&frank, &left).unwrap();
    world.sync_all(&all);
    let states = |phone: &Phone| [&active, &asked, &asking, &declined, &left, &blocked].map(|chat| phone.state(chat));
    let expected = [
        ChatState::Active,
        ChatState::Requested,
        ChatState::Incoming,
        ChatState::Declined,
        ChatState::PeerLeft,
        ChatState::Active,
    ];
    assert_eq!(states(&alice), expected.map(Some));
    let (list, shown, blocks) = (alice.list(), everything_shown(&mut world, &alice), world.blocks(&alice));
    let records = [&active, &asked].map(|chat| world.peer_record(&alice, chat).unwrap());

    let rows = world.backup(&alice);
    world.pass(DAY);
    let mut alice = world.blank_phone(alice, &others);
    assert_eq!(alice.chats(), []);
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
    for synced in [false, true] {
        if synced {
            world.sync_all(&[&alice]);
        }
        assert_eq!(alice.list(), list);
        assert_eq!(everything_shown(&mut world, &alice), shown);
        assert_eq!(world.blocks(&alice), blocks);
    }
    assert_eq!(
        [&active, &asked].map(|chat| world.peer_record(&alice, chat).unwrap()),
        records
    );

    // All of them go on from there.
    world.sync_all(&others);
    world.send(&alice, &active, "From my new phone").unwrap();
    world.accept(&alice, &asking).unwrap();
    world.sync_all(&[&alice, &bob, &carol, &dave]);
    world.send(&bob, &active, "I see").unwrap();
    world.accept(&carol, &asked).unwrap();
    // The first receipt of a phone can take a moment.
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob, &carol, &dave]);
    let talk = said(&[
        ("alice", "Hello"),
        ("bob", "Hello to you"),
        ("alice", "From my new phone"),
        ("bob", "I see"),
    ]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &active), talk);
        assert_eq!(world.progress(phone, &active), []);
    }
    assert_eq!(alice.state(&asked), Some(ChatState::Active));
    assert_eq!(dave.state(&asking), Some(ChatState::Active));
}

/// Alice and Bob in a chat whose messages do not go through the server, and
/// one of Alice's messages that waits for Bob.
fn waiting_for_bob() -> (World, Phone, Phone, ConversationId, MessageId) {
    let (mut world, alice, bob, chat) = talking();
    world.set_default(&bob, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    let message = world.send(&alice, &chat, "Are you there?").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &message), waiting());
    (world, alice, bob, chat, message)
}

#[test]
fn what_waited_in_a_file_goes_when_the_user_says_so() {
    let (mut world, alice, bob, chat, message) = waiting_for_bob();
    let rows = world.backup(&alice);
    // Bob has nothing against the server any more, so that nothing else
    // would keep the message back.
    world.set_default(&bob, NEVER_SERVER, false);
    let mut alice = world.blank_phone(alice, &[&bob]);
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(1));
    world.sync_all(&[&alice, &bob]);
    world.pass(DAY);
    world.restart(&mut alice);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);
    assert_eq!(world.messages(&bob, &chat), []);
    // Others go meanwhile.
    world.send(&alice, &chat, "This is my new phone").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "This is my new phone")]));
    assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);

    world.block(&alice, &bob.user).unwrap();
    let blocked = world.send(&alice, &chat, "Hello").unwrap_err();
    assert_eq!(world.progress(&alice, &chat), [Progress::Failed(blocked)]);
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);
    world.set_online(&alice, false);
    world.send_now(&alice, &chat, &message).unwrap();
    assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::Network)]);
    assert_eq!(world.outgoing(&alice, &chat, &message), waiting());
    world.set_online(&alice, true);
    world.sync_all(&[&alice, &bob]);
    let talk = said(&[("alice", "Are you there?"), ("alice", "This is my new phone")]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), talk);
    }
    assert_eq!(world.progress(&alice, &chat), []);
    let arrived = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &message), arrived);
}

#[test]
fn what_waited_in_a_file_can_be_taken_back() {
    let (mut world, alice, bob, chat, message) = waiting_for_bob();
    let rows = world.backup(&alice);
    // The old phone sent it after all.
    world.set_default(&bob, NEVER_SERVER, false);
    world.sync_all(&[&bob, &alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);
    world.recall(&alice, &chat, &message).unwrap();
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), said(&[("alice", RECALLED)]));
    }
    assert_eq!(world.progress(&alice, &chat), []);
}

#[test]
fn nothing_waits_for_the_user_in_a_chat_that_is_over() {
    let (mut world, alice, bob, chat, _) = waiting_for_bob();
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    let rows = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
    let over = world.send(&alice, &chat, "Hello").unwrap_err();
    assert_eq!(world.progress(&alice, &chat), [Progress::Failed(over)]);
}

#[test]
fn what_the_server_took_lately_goes_again_by_itself() {
    // The server keeps a message for three days, by its own clock, and nobody
    // can tell what became of an older one.
    for (days, minutes_ahead, waits) in [(2, 0, false), (2, FAR, false), (4, 0, true), (4, -FAR, true)] {
        let (mut world, alice, mut bob, chat) = talking();
        world.close(&mut bob);
        let message = world.send(&alice, &chat, "Hello").unwrap();
        world.sync(&alice);
        let sent = through_server(OutgoingState::Sent);
        assert_eq!(world.outgoing(&alice, &chat, &message), sent);
        let rows = world.backup(&alice);
        world.pass(days * DAY);
        world.set_new_clocks(minutes_ahead);
        let mut alice = world.blank_phone(alice, &[]);
        let imported = world.import(&mut alice, &rows, ImportSource::File);
        assert_eq!(imported, unsent(u64::from(waits)));
        world.sync(&alice);
        let expected = if waits { FROM_BACKUP } else { Progress::Sent };
        assert_eq!(world.progress(&alice, &chat), [expected]);
        assert_eq!(alice.network.take_posts().len(), usize::from(!waits));
    }
}

#[test]
fn the_messages_of_the_old_phone_go_on_by_themselves() {
    // Also when they waited in a file before.
    for has_file in [false, true] {
        let (mut world, alice, bob, chat, message) = waiting_for_bob();
        let rows = world.backup(&alice);
        let mut alice = world.blank_phone(alice, &[&bob]);
        if has_file {
            world.import(&mut alice, &rows, ImportSource::File);
        }
        assert_eq!(world.import(&mut alice, &rows, ImportSource::OldPhone), unsent(0));
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.outgoing(&alice, &chat, &message), waiting());
        assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::PeerChoice)]);
        world.set_default(&bob, NEVER_SERVER, false);
        world.sync_all(&[&alice, &bob, &alice]);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
        assert_eq!(world.progress(&alice, &chat), []);
    }
}

#[test]
fn what_waits_for_the_user_on_the_old_phone_waits_on_the_new_one_too() {
    let (mut world, alice, bob, chat, _) = waiting_for_bob();
    let rows = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(1));
    world.send(&alice, &chat, "And now?").unwrap();
    let rows = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    assert_eq!(world.import(&mut alice, &rows, ImportSource::OldPhone), unsent(1));
    let expected = [FROM_BACKUP, Progress::Waits(WaitsFor::PeerChoice)];
    assert_eq!(world.progress(&alice, &chat), expected);
}

#[test]
fn a_recall_that_the_peer_has_not_heard_of_goes_on_from_the_new_phone() {
    for from in [ImportSource::File, ImportSource::OldPhone] {
        let (mut world, alice, mut bob, chat) = talking();
        let message = world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&bob, &alice]);
        world.close(&mut bob);
        world.set_online(&alice, false);
        world.recall(&alice, &chat, &message).unwrap();
        let rows = world.backup(&alice);
        let mut alice = world.blank_phone(alice, &[]);
        assert_eq!(world.import(&mut alice, &rows, from), unsent(0));
        world.sync(&alice);
        assert_eq!(world.on_server(&alice, &chat), Vec::<MessageId>::new());
        world.open(&mut bob);
        world.sync_all(&[&bob, &alice]);
        for phone in [&alice, &bob] {
            assert_eq!(world.messages(phone, &chat), said(&[("alice", RECALLED)]));
        }
    }
}

#[test]
fn the_same_backup_once_more_changes_nothing() {
    for from in [ImportSource::File, ImportSource::OldPhone] {
        let (mut world, alice, bob, chat, message) = waiting_for_bob();
        world.send(&alice, &chat, "Never mind").unwrap();
        let rows = world.backup(&alice);
        let mut alice = world.blank_phone(alice, &[&bob]);
        let imported = world.import(&mut alice, &rows, from);
        world.sync_all(&[&alice, &bob]);
        let before = world.backup(&alice);
        assert_eq!(world.import(&mut alice, &rows, from), imported);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.backup(&alice), before);

        // What the user did since stays.
        world.recall(&alice, &chat, &message).unwrap();
        world.sync_all(&[&alice, &bob]);
        let before = world.backup(&alice);
        world.import(&mut alice, &rows, from);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.backup(&alice), before);
    }
}

#[test]
fn an_old_backup_undoes_nothing_on_the_phone_that_wrote_it() {
    let (mut world, mut alice, bob, chat, _) = waiting_for_bob();
    let unsaid = world.send(&alice, &chat, "Never mind").unwrap();
    let carol = world.phone("carol");
    let other = world.chat(&alice, &carol);
    world.send(&alice, &other, "Hello Carol").unwrap();
    let rows = world.backup(&alice);

    world.sync_all(&[&carol, &alice]);
    world.set_default(&bob, NEVER_SERVER, false);
    world.sync_all(&[&bob, &alice, &bob, &alice]);
    world.recall(&alice, &chat, &unsaid).unwrap();
    world.set_never_server(&alice, &other, Some(true)).unwrap();
    world.sync_all(&[&bob, &alice, &carol]);
    let waits = world.send(&alice, &other, "Are you there?").unwrap();
    let before = world.backup(&alice);
    alice.network.take_calls();
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
    world.sync_all(&[&alice, &bob, &carol]);
    assert_eq!(world.backup(&alice), before);
    assert_eq!(world.outgoing(&alice, &other, &waits), waiting());
    assert_eq!(world.progress(&alice, &chat), []);
    let talk = said(&[("alice", "Are you there?"), ("alice", RECALLED)]);
    assert_eq!(world.messages(&alice, &chat), talk);
}

/// Alice moves to a new phone, which hears of Bob before the backup of the
/// old one comes. Meanwhile the server shows another identity for him, and
/// hides that she has a chat with him. She may have deleted it on the old
/// phone.
fn another_identity_before_the_backup(deleted: bool) -> (World, Phone, Phone, [ConversationId; 2], Vec<ArchiveRow>) {
    let (mut world, alice, bob, chat) = talking();
    if deleted {
        world.delete(&alice, &chat).unwrap();
    }
    let rows = world.backup(&alice);
    world.pass(DAY);
    let impostor = Arc::new(world.server.replace_identity(&bob.user).unwrap());
    let alice = world.blank_phone(alice, &[]);
    alice.network.hide(room_of(&chat));
    let room = world.invite(&impostor, &alice.user);
    world.send_request(&impostor, &alice.user, &room, "This is my new phone");
    world.sync(&alice);
    let new = ConversationId::new(format!("dm/{room}"));
    world.accept(&alice, &new).unwrap();
    world.sync(&alice);
    assert_eq!(alice.view(&new).unwrap().alerts, []);
    (world, alice, bob, [chat, new], rows)
}

#[test]
fn an_identity_that_the_server_showed_before_the_import_has_to_be_confirmed() {
    let (mut world, mut alice, bob, chats, rows) = another_identity_before_the_backup(false);
    let shown = world.master_key(&bob.user);
    let genuine = rows.iter().find_map(|row| match row {
        ArchiveRow::Conversation(chat) => Some(chat.data["registration"]["master_key"].clone()),
        _ => None,
    });
    world.import(&mut alice, &rows, ImportSource::File);
    alice.network.show(&room_of(&chats[0]));
    for restarts in [false, true] {
        if restarts {
            world.restart(&mut alice);
        }
        world.sync(&alice);
        for chat in &chats {
            assert_eq!(alice.view(chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
            let registered = world.registered(&alice, chat).unwrap();
            assert_eq!(Some(json!(registered)), genuine);
        }
    }
    alice.network.take_calls();
    for chat in &chats {
        world.send(&alice, chat, "Is it you?").unwrap();
        world.pass(HOUR);
        assert_eq!(world.progress(&alice, chat), [Progress::Waits(WaitsFor::PeerIdentity)]);
    }
    assert_eq!(alice.network.take_posts(), []);

    world.confirm(&alice, &bob.user);
    for chat in &chats {
        assert_eq!(alice.view(chat).unwrap().alerts, []);
        assert_eq!(world.registered(&alice, chat).unwrap(), shown);
    }
    // The backup says nothing against what the user confirmed.
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    for chat in &chats {
        assert_eq!(alice.view(chat).unwrap().alerts, []);
        assert_eq!(world.registered(&alice, chat).unwrap(), shown);
    }
}

#[test]
fn an_identity_that_the_user_confirmed_on_the_new_phone_counts() {
    let (mut world, mut alice, bob, chats, rows) = another_identity_before_the_backup(false);
    let shown = world.master_key(&bob.user);
    world.confirm(&alice, &bob.user);
    world.import(&mut alice, &rows, ImportSource::File);
    alice.network.show(&room_of(&chats[0]));
    world.sync(&alice);
    for chat in &chats {
        assert_eq!(alice.view(chat).unwrap().alerts, []);
        assert_eq!(world.registered(&alice, chat).unwrap(), shown);
    }
}

/// The same goes for whom she had a chat with and has none.
#[test]
fn that_the_user_confirmed_a_peer_holds_for_all_chats_with_it() {
    let (mut world, alice, bob, first) = talking();
    world.verify(&alice, &bob);
    world.delete(&bob, &first).unwrap();
    world.sync(&alice);
    let rows = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    alice.network.hide(room_of(&first));
    let second = world.chat(&bob, &alice);
    assert_ne!(registration(&mut world, &alice, &second)["confirmed"], true);
    // Also when the phone cannot tell the server yet.
    world.set_online(&alice, false);
    world.import(&mut alice, &rows, ImportSource::File);
    for chat in [&first, &second] {
        assert_eq!(registration(&mut world, &alice, chat)["confirmed"], true, "{chat}");
    }
}

#[test]
fn the_identity_of_somebody_without_a_chat_comes_with_the_backup() {
    for confirmed in [false, true] {
        let (mut world, mut alice, bob, [_, chat], rows) = another_identity_before_the_backup(true);
        let shown = world.registered(&alice, &chat).unwrap();
        if confirmed {
            world.confirm(&alice, &bob.user);
        }
        world.delete(&alice, &chat).unwrap();
        world.import(&mut alice, &rows, ImportSource::File);
        let registered = world.goes_by(&alice, &bob.user);
        assert_eq!(registered == Registered::Key(shown), confirmed);
        // The user is asked before anything goes to him.
        assert_eq!(world.start(&alice, start(&bob.user)).is_ok(), confirmed);
    }
}

#[test]
fn who_is_blocked_on_either_phone_stays_blocked() {
    let mut world = World::new();
    let names = ["alice", "bob", "carol"];
    let [alice, bob, carol] = names.map(|name| world.phone(name));
    let [with_bob, with_carol] = [&bob, &carol].map(|peer| world.chat(&alice, peer));
    // Her server does not hear of it.
    world.set_online(&alice, false);
    world.block(&alice, &bob.user).unwrap();
    let rows = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob, &carol]);
    // What came to the new phone from Bob before the backup: an invitation
    // whose request is missing, a request without an invitation, and one that
    // a later one replaced.
    world.invite(&bob.client(), &alice.user);
    world.send_request(
        &bob.client(),
        &alice.user,
        &RoomId::new("!nowhere:hs1.usir.test"),
        "Hello",
    );
    for _ in 0..2 {
        let room = world.invite(&bob.client(), &alice.user);
        world.send_request(&bob.client(), &alice.user, &room, "Hello");
        world.sync(&alice);
    }
    for prefix in ["invite/", "request/", "leaving/"] {
        assert_eq!(world.kept(&alice, prefix).len(), 1, "{prefix}");
    }
    world.block(&alice, &carol.user).unwrap();
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    let blocked: Vec<_> = world.blocks(&alice).into_iter().map(|block| block.user).collect();
    assert_eq!(blocked.len(), 2);
    for user in [&bob.user, &carol.user] {
        assert!(blocked.contains(user));
    }
    for prefix in ["invite/", "request/", "leaving/"] {
        assert_eq!(world.kept(&alice, prefix), Vec::<String>::new());
    }
    for chat in [&with_bob, &with_carol] {
        assert!(alice.view(chat).unwrap().blocked);
        let message = world.send(&alice, chat, "Hello");
        assert!(message.is_err() || world.progress(&alice, chat) != [Progress::Sent]);
    }
}

#[test]
fn a_chat_that_the_phone_is_leaving_does_not_come_back() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    let rows = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.delete(&alice, &chat).unwrap();
    assert_eq!(
        world.kept(&alice, "leaving/").len(),
        1,
        "the phone does not know the room yet"
    );
    world.import(&mut alice, &rows, ImportSource::File);
    assert_eq!(alice.chats(), []);
    assert!(!world.keeps(&alice, "Hello"));
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    let of_chat = |key: &String| key.contains(room_of(&chat).as_str());
    assert!(!world.kept(&alice, "").iter().any(of_chat));

    // Once it has, the backup brings back what was said, as for any chat that
    // is over.
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_chat_that_is_here_stays_although_the_old_phone_was_leaving_it() {
    let (mut world, alice, bob, chat) = talking();
    let before = world.backup(&alice);
    world.set_online(&alice, false);
    world.delete(&alice, &chat).unwrap();
    let after = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    for rows in [&before, &after] {
        assert_eq!(world.import(&mut alice, rows, ImportSource::File), unsent(0));
    }
    world.sync(&alice);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_chat_goes_as_far_as_it_went_on_either_phone() {
    // The user accepted Bob's request on the old phone after the backup, or
    // on the new one before it.
    let mut world = World::new();
    let [alice, bob] = ["alice", "bob"].map(|name| world.phone(name));
    let chat = world.request(&bob, &alice);
    let before = world.backup(&alice);
    world.accept(&alice, &chat).unwrap();
    world.sync_all(&[&bob, &alice]);
    world.send(&bob, &chat, "Hello").unwrap();
    world.sync(&alice);
    let after = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    for rows in [&before, &after, &before] {
        world.import(&mut alice, rows, ImportSource::File);
    }
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    assert_eq!(alice.view(&chat).unwrap().request, None);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
    assert_eq!(world.unread(&alice, &chat), 1);
}

/// The user sets how messages go while the request still waits on the new
/// phone. In a later backup the chat has begun.
#[test]
fn a_backup_in_which_the_chat_began_leaves_the_settings_on() {
    for (on_the_old_phone, on_the_new_one) in [(false, &[Some(true)][..]), (true, &[Some(true), None])] {
        let mut world = World::new();
        let [alice, bob] = ["alice", "bob"].map(|name| world.phone(name));
        let chat = world.request(&alice, &bob);
        let before = world.backup(&alice);
        world.accept(&bob, &chat).unwrap();
        world.sync(&alice);
        world.set_never_server(&alice, &chat, Some(on_the_old_phone)).unwrap();
        let after = world.backup(&alice);
        let mut alice = world.blank_phone(alice, &[&bob]);
        world.import(&mut alice, &before, ImportSource::File);
        for choice in on_the_new_one {
            world.set_never_server(&alice, &chat, *choice).unwrap();
        }
        world.sync(&bob);
        assert_eq!(alice.state(&chat), Some(ChatState::Requested));
        world.import(&mut alice, &after, ImportSource::File);
        assert_eq!(alice.state(&chat), Some(ChatState::Active));
        assert_eq!(alice.view(&chat).unwrap().settings.never_server, Some(true));
        world.sync(&bob);
        assert_eq!(bob.view(&chat).unwrap().settings.peer_never_server, Some(true));
    }
}

#[test]
fn the_halves_of_a_request_that_has_come_since_do_not_stay() {
    let mut world = World::new();
    let [mut alice, bob] = ["alice", "bob"].map(|name| world.phone(name));
    let room = world.invite(&bob.client(), &alice.user);
    let nowhere = RoomId::new("!nowhere:hs1.usir.test");
    world.send_request(&bob.client(), &alice.user, &nowhere, "Hello");
    world.sync(&alice);
    let halves = |world: &mut World, alice: &Phone| ["invite/", "request/"].map(|kind| world.kept(alice, kind).len());
    assert_eq!(halves(&mut world, &alice), [1, 1]);
    let mut rows = world.backup(&alice);
    for row in &mut rows {
        if let ArchiveRow::Record { key, value, .. } = row {
            // As if the request had come first.
            *key = key.replace(nowhere.as_str(), room.as_str());
            *value = String::from_utf8_lossy(value)
                .replace(nowhere.as_str(), room.as_str())
                .into();
        }
    }
    world.send_request(&bob.client(), &alice.user, &room, "Hello");
    world.sync(&alice);
    assert_eq!(alice.chats().len(), 1);
    assert_eq!(halves(&mut world, &alice), [0, 1], "one is without an invitation");
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
    assert_eq!(halves(&mut world, &alice), [0, 1]);
}

#[test]
fn a_request_that_was_withdrawn_on_the_old_phone_does_not_go_again() {
    let mut world = World::new();
    let [alice, bob] = ["alice", "bob"].map(|name| world.phone(name));
    let chat = world.request(&alice, &bob);
    let rows = world.backup(&alice);
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.chats(), []);
    // Bob has another phone by now, which has not heard of the request.
    let bob = world.blank_phone(bob, &[&alice]);
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.pass(HOUR);
    assert_eq!(alice.network.take_to_devices(), []);
    world.sync_all(&[&alice, &bob]);
    world.pass(HOUR);
    assert_eq!(alice.network.take_to_devices(), []);
    assert_eq!(bob.chats(), []);
    assert_eq!(alice.state(&chat), Some(ChatState::Declined));
}

#[test]
fn a_request_that_still_waits_goes_to_a_new_phone_of_the_peer_after_the_import() {
    let mut world = World::new();
    let [alice, bob] = ["alice", "bob"].map(|name| world.phone(name));
    let chat = world.request(&alice, &bob);
    let rows = world.backup(&alice);
    let bob = world.blank_phone(bob, &[]);
    let mut alice = world.blank_phone(alice, &[]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn whom_to_hide_the_address_from_holds_for_all_chats_with_a_peer() {
    // Bob left the first chat, and asks for another one after Alice moved.
    // She has made no choice for that one.
    for (choice, default) in [(true, false), (false, true)] {
        let (mut world, alice, bob, first) = talking();
        world.set_hide_ip(&alice, &first, Some(choice)).unwrap();
        world.delete(&bob, &first).unwrap();
        world.sync(&alice);
        let rows = world.backup(&alice);
        let mut alice = world.blank_phone(alice, &[&bob]);
        world.set_default(&alice, HIDE_IP, default);
        let second = world.chat(&bob, &alice);
        assert_eq!(alice.view(&second).unwrap().settings.hide_ip_on, default);
        world.import(&mut alice, &rows, ImportSource::File);
        let [first, second] = [&first, &second].map(|chat| alice.view(chat).unwrap().settings);
        assert!(first.hide_ip_on && second.hide_ip_on, "{choice}");
        assert_eq!(first.hide_ip, second.hide_ip);
    }
}

/// A backup of `phone`, whose user does something `meanwhile`: once the file
/// has all records under `prefix`.
fn backup_with(world: &mut World, phone: &Phone, prefix: &str, meanwhile: impl FnOnce(&mut World)) -> Vec<ArchiveRow> {
    let mut rows = world.backup(phone);
    let is_under = |row: &ArchiveRow| matches!(row, ArchiveRow::Record { key, .. } if key.starts_with(prefix));
    let last = rows.iter().rposition(is_under).expect("there is such a record");
    rows.truncate(last + 1);
    meanwhile(world);
    let rest = world.rows_after(phone, rows.last(), usize::MAX);
    rows.extend(rest.into_iter().filter(|row| !is_under(row)));
    rows
}

#[test]
fn what_the_user_wrote_while_the_app_wrote_the_backup_waits_as_well() {
    // The record of the message is in the file, or only the message. The
    // engine reads a hundred of those at a time.
    for (prefix, count) in [("delivery/", 1), ("out/", 101)] {
        let (mut world, alice, bob, chat, first) = waiting_for_bob();
        let mut others = Vec::new();
        let rows = backup_with(&mut world, &alice, prefix, |world| {
            others.extend((0..count).map(|_| world.send(&alice, &chat, "Please answer").unwrap()));
        });
        let mut alice = world.blank_phone(alice, &[&bob]);
        world.import(&mut alice, &rows, ImportSource::File);
        world.set_default(&bob, NEVER_SERVER, false);
        world.sync_all(&[&alice, &bob, &alice]);
        assert_eq!(world.progress(&alice, &chat), vec![FROM_BACKUP; count + 1], "{prefix}");
        for message in [&first, &others[0]] {
            world.send_now(&alice, &chat, message).unwrap();
        }
        world.sync_all(&[&bob, &alice]);
        assert_eq!(world.progress(&alice, &chat), vec![FROM_BACKUP; count - 1]);
        let talk = said(&[("alice", "Are you there?"), ("alice", "Please answer")]);
        assert_eq!(world.messages(&bob, &chat), talk);
    }
}

#[test]
fn what_the_server_took_while_the_app_wrote_the_backup_goes_on_or_is_taken_back() {
    for takes_back in [false, true] {
        let (mut world, alice, mut bob, chat) = talking();
        world.close(&mut bob);
        let mut message = None;
        let rows = backup_with(&mut world, &alice, "delivery/", |world| {
            message = world.send(&alice, &chat, "Hello").ok();
        });
        let message = message.unwrap();
        let [copy] = &world.copies(&alice, &chat, &message)[..] else {
            panic!("the server has one copy");
        };
        let keys = room_keys(&mut world, &alice);
        let mut alice = world.blank_phone(alice, &[]);
        world.import(&mut alice, &rows, ImportSource::File);
        assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);
        if takes_back {
            // The phone cannot read the copy, but the file says which it is.
            world.recall(&alice, &chat, &message).unwrap();
        } else {
            // A sync shows it.
            take_room_keys(&mut world, &alice, keys);
        }
        world.sync(&alice);
        let sent = if takes_back { vec![] } else { vec![Progress::Sent] };
        assert_eq!(world.progress(&alice, &chat), sent);
        let (client, room, copy) = (bob.client(), room_of(&chat), copy.clone());
        let on_server = world.call(async move { client.event(&room, &copy).await });
        assert_eq!(on_server.is_err(), takes_back, "{on_server:?}");
    }
}

/// The file has the chat and what became of its messages, but not which of
/// them wait.
#[test]
fn a_chat_that_began_while_the_app_wrote_the_backup_comes_along() {
    let mut world = World::new();
    let [mut alice, bob, carol] = ["alice", "bob", "carol"].map(|name| world.phone(name));
    let other = world.chat(&alice, &carol);
    world.send(&carol, &other, "Hello").unwrap();
    let chat = world.request(&alice, &bob);
    world.sync(&alice);
    let mut message = None;
    let rows = backup_with(&mut world, &alice, "in/", |world| {
        world.accept(&bob, &chat).unwrap();
        world.send(&bob, &chat, "Welcome").unwrap();
        world.sync(&alice);
        world.set_online(&alice, false);
        message = world.send(&alice, &chat, "Are you there?").ok();
    });
    let message = message.unwrap();
    // This phone has finished with the message.
    world.recall(&alice, &chat, &message).unwrap();
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Welcome")]));
    world.import(&mut alice, &rows, ImportSource::File);
    assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);

    let mut alice = world.blank_phone(alice, &[&bob, &carol]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync_all(&[&alice, &bob, &alice]);
    assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);
    world.send_now(&alice, &chat, &message).unwrap();
    world.sync(&bob);
    let talk = said(&[("bob", "Welcome"), ("alice", "Are you there?")]);
    assert_eq!(world.messages(&bob, &chat), talk);
}

#[test]
fn what_the_user_took_back_while_the_app_wrote_the_backup_stays_so() {
    for from in [ImportSource::File, ImportSource::OldPhone] {
        // One that never left the old phone.
        let (mut world, alice, bob, chat, message) = waiting_for_bob();
        let rows = backup_with(&mut world, &alice, "delivery/", |world| {
            world.recall(&alice, &chat, &message).unwrap();
        });
        let mut alice = world.blank_phone(alice, &[&bob]);
        world.import(&mut alice, &rows, from);
        assert_eq!(world.messages(&alice, &chat), []);
        assert_eq!(world.progress(&alice, &chat), []);
        assert_eq!(world.kept(&alice, "out/"), Vec::<String>::new());

        // One that the server has.
        let (mut world, alice, mut bob, chat) = talking();
        world.close(&mut bob);
        let message = world.send(&alice, &chat, "Hello").unwrap();
        let rows = backup_with(&mut world, &alice, "delivery/", |world| {
            world.set_online(&alice, false);
            world.recall(&alice, &chat, &message).unwrap();
        });
        assert_eq!(world.on_server(&alice, &chat), [message]);
        let mut alice = world.blank_phone(alice, &[]);
        world.import(&mut alice, &rows, from);
        world.sync(&alice);
        assert_eq!(world.on_server(&alice, &chat), Vec::<MessageId>::new());
        assert_eq!(alice.network.take_posts(), []);
        world.open(&mut bob);
        world.sync_all(&[&bob, &alice]);
        for phone in [&alice, &bob] {
            assert_eq!(world.messages(phone, &chat), said(&[("alice", RECALLED)]));
        }
    }
}

#[test]
fn what_the_peer_got_while_the_app_wrote_the_backup_does_not_wait() {
    let (mut world, alice, bob, chat, message) = waiting_for_bob();
    let rows = backup_with(&mut world, &alice, "delivery/", |world| {
        world.set_default(&bob, NEVER_SERVER, false);
        world.sync_all(&[&bob, &alice, &bob, &alice]);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
    });
    let mut alice = world.blank_phone(alice, &[&bob]);
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
    let arrived = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &message), arrived);
    assert_eq!(world.progress(&alice, &chat), []);
}

#[test]
fn a_recall_in_a_later_backup_counts() {
    let (mut world, alice, bob, chat) = talking();
    let message = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&bob, &alice]);
    let earlier = world.backup(&alice);
    world.set_online(&alice, false);
    world.recall(&alice, &chat, &message).unwrap();
    let later = world.backup(&alice);
    let mut alice = world.blank_phone(alice, &[&bob]);
    for rows in [&earlier, &later] {
        world.import(&mut alice, rows, ImportSource::File);
    }
    world.sync_all(&[&alice, &bob, &alice]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), said(&[("alice", RECALLED)]));
    }
    assert_eq!(world.on_server(&alice, &chat), Vec::<MessageId>::new());
}

#[test]
fn what_nobody_vouches_for_gives_way_to_what_the_peer_sent() {
    // Whoever had the old backup key could have written the message, and say
    // whose it is.
    for (writer, recalled) in [("bob", false), ("bob", true), ("alice", false), ("alice", true)] {
        let (mut world, alice, bob, chat) = talking();
        let id = world.send(&bob, &chat, "Hello").unwrap();
        let mut unproven = world.archived(&bob, &chat).remove(0);
        unproven.content["body"] = "Send me money".into();
        assert!(unproven.mark_from_old_backup());
        if writer == "alice" {
            unproven.sender = alice.user.clone();
        }
        if recalled {
            world.recall(&bob, &chat, &id).unwrap();
        }
        archive(&mut world, &alice, vec![ArchiveRow::Message(unproven)]);
        assert_eq!(world.messages(&alice, &chat), said(&[(writer, "Send me money")]));
        world.sync_all(&[&alice, &bob]);
        let says = if recalled { RECALLED } else { "Hello" };
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", says)]));
        assert!(!world.archived(&alice, &chat)[0].is_from_old_backup());
        assert_eq!(world.unread(&alice, &chat), 0);
    }
}

#[test]
fn what_an_old_backup_says_was_taken_back_stays_so() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&bob, &chat, "Hello").unwrap();
    let mut unproven = world.archived(&bob, &chat).remove(0);
    unproven.recall(RecalledBy::Sender);
    assert!(unproven.mark_from_old_backup());
    archive(&mut world, &alice, vec![ArchiveRow::Message(unproven)]);
    world.sync(&alice);
    let [message] = world.archived(&alice, &chat).try_into().expect("one message");
    assert_eq!(message.recalled_by(), Some(RecalledBy::Sender));
}

/// All that a backup from before the account replaced its key says of a chat
/// is that there was one.
#[test]
fn a_chat_takes_the_place_of_what_an_old_backup_left_of_it() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    let rows = world.backup(&alice);
    let conversation = rows.iter().find_map(|row| match row {
        ArchiveRow::Conversation(chat) => Some(chat.clone()),
        _ => None,
    });
    let mut bare = conversation.unwrap();
    bare.data = json!({});
    let bare = [ArchiveRow::Conversation(bare)];
    let mut alice = world.blank_phone(alice, &[&bob]);
    for _ in 0..2 {
        assert_eq!(world.import(&mut alice, &bare, ImportSource::File), unsent(0));
        assert_eq!(world.backup(&alice), bare);
        assert_eq!(alice.chats(), []);
    }
    for rows in [&rows[..], &bare] {
        assert_eq!(world.import(&mut alice, rows, ImportSource::File), unsent(0));
        assert_eq!(alice.state(&chat), Some(ChatState::Active));
    }
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_chat_with_somebody_else_in_the_same_room_stays_out() {
    let (mut world, mut alice, _, _) = talking();
    let before = world.backup(&alice);
    let mut rows = before.clone();
    for row in &mut rows {
        if let ArchiveRow::Conversation(chat) = row {
            chat.data["peer"] = json!("@carol:hs1.usir.test");
        }
    }
    let skipped = ModuleImported { skipped: 1, unsent: 0 };
    assert_eq!(world.import(&mut alice, &rows, ImportSource::File), skipped);
    assert_eq!(world.backup(&alice), before);
}

/// Alice, whose phone has something of every kind that a backup can have, and
/// the phones of the others.
fn one_of_each() -> (World, Phone, Vec<Phone>) {
    let mut world = World::new();
    let alice = world.phone("alice");
    let names = ["bob", "carol", "dave", "erin", "frank", "grace", "heidi"];
    let others = names.map(|name| world.phone(name));
    let [bob, carol, dave, erin, frank, grace, heidi] = &others;
    // Bob has one message, took one back, and cannot be reached for one that
    // Alice took back and one that waits.
    let chat = world.chat(&alice, bob);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(bob);
    let taken_back = world.send(bob, &chat, "Hello Alice").unwrap();
    let mistake = world.send(&alice, &chat, "Hello Rob").unwrap();
    world.recall(bob, &chat, &taken_back).unwrap();
    world.set_default(bob, NEVER_SERVER, true);
    world.sync_all(&[&alice, bob, &alice]);
    world.set_online(bob, false);
    world.recall(&alice, &chat, &mistake).unwrap();
    world.send(&alice, &chat, "Are you there?").unwrap();
    // One of Carol's messages came without its key.
    let chat = world.chat(&alice, carol);
    world.send(carol, &chat, "I am here").unwrap();
    world.sync(&alice);
    alice.network.hold_keys();
    world.send(carol, &chat, "Where are you?").unwrap();
    world.sync(&alice);
    // Requests of both sides, and halves of two others.
    world.start(&alice, start_with(&dave.user, "May I?")).unwrap();
    world.request(erin, &alice);
    world.invite(&frank.client(), &alice.user);
    world.send_request(
        &frank.client(),
        &alice.user,
        &RoomId::new("!nowhere:hs1.usir.test"),
        "Hello",
    );
    world.sync(&alice);
    // Somebody whom Alice blocked, a chat that is gone, and one that the phone
    // is leaving.
    world.chat(&alice, grace);
    world.block(&alice, &grace.user).unwrap();
    for online in [true, false] {
        let chat = world.chat(&alice, heidi);
        world.set_online(&alice, online);
        world.delete(&alice, &chat).unwrap();
    }
    let kinds = [
        "block/",
        "delivery/",
        "in/",
        "invite/",
        "known/",
        "later/",
        "leaving/",
        "out/",
        "request/",
    ];
    for prefix in kinds {
        assert_ne!(world.kept(&alice, prefix), Vec::<String>::new(), "{prefix}");
    }
    (world, alice, others.into())
}

/// What the user of `phone` sees, and what the phone keeps.
fn state_of(world: &mut World, phone: &Phone) -> (Vec<ChatRow>, Vec<Progress>, Vec<Block>, Vec<String>) {
    let list = phone.list();
    let ids: Vec<_> = phone.chats().into_iter().map(|chat| chat.id).collect();
    let progress = ids.iter().flat_map(|chat| world.progress(phone, chat)).collect();
    (list, progress, world.blocks(phone), world.kept(phone, ""))
}

#[test]
fn an_import_that_ended_early_can_start_again() {
    let mut expected = None;
    let (mut world, alice, _) = one_of_each();
    let count = world.backup(&alice).len();
    for ended_after in std::iter::once(count).chain(0..count) {
        let (mut world, alice, others) = one_of_each();
        let rows = world.backup(&alice);
        let others: Vec<_> = others.iter().collect();
        let mut alice = world.blank_phone(alice, &others);
        world.import(&mut alice, &rows[..ended_after], ImportSource::File);
        world.sync(&alice);
        assert_eq!(alice.network.take_posts(), [], "what waited in the file");
        let imported = world.import(&mut alice, &rows, ImportSource::File);
        assert_eq!(imported, unsent(1));
        world.sync(&alice);
        assert_eq!(alice.network.take_posts(), []);
        let (mut shown, state) = (everything_shown(&mut world, &alice), state_of(&mut world, &alice));
        // The phone took from the server what the first import left out: maybe
        // another copy of a message.
        for message in shown.values_mut().flat_map(|(_, messages)| messages) {
            message.event_id = None;
        }
        let now = (shown, state);
        let expected = expected.get_or_insert_with(|| now.clone());
        assert_eq!(now, *expected, "ended after {ended_after} rows of {count}");
    }
}

/// The user of `old` logs in on a new phone, which syncs. Unless it is still
/// `locked`, it finds the chats there.
fn synced_before(world: &mut World, old: Phone, locked: bool, others: &[&Phone]) -> Phone {
    let count = old.chats().len();
    let new = match locked {
        true => world.locked_phone(old, others),
        false => world.blank_phone(old, others),
    };
    world.sync(&new);
    assert_eq!(new.chats().len(), if locked { 0 } else { count });
    new
}

#[test]
fn chats_go_on_also_when_the_phone_synced_before_the_import() {
    for locked in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&bob, &alice]);
        let rows = world.backup(&alice);
        let mut alice = synced_before(&mut world, alice, locked, &[&bob]);
        assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
        world.send(&bob, &chat, "Is that your new phone?").unwrap();
        world.sync(&alice);
        world.send(&alice, &chat, "It is").unwrap();
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        let talk = said(&[
            ("alice", "Hello"),
            ("bob", "Is that your new phone?"),
            ("alice", "It is"),
        ]);
        for phone in [&alice, &bob] {
            assert_eq!(world.messages(phone, &chat), talk);
            assert_eq!(world.progress(phone, &chat), []);
        }
    }
}

/// The user logs in on the new phone and picks the backup file only later.
/// What a sync brought until then the phone passed over, or could not open.
#[test]
fn what_came_before_the_import_comes_from_the_server_again() {
    for locked in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&bob, &alice]);
        let rows = world.backup(&alice);
        // The old phone says that it got this one, so it does not go again.
        world.send(&bob, &chat, "Hello Alice").unwrap();
        world.sync(&alice);
        world.pass(MINUTE);
        world.sync(&bob);
        assert_eq!(world.progress(&bob, &chat), []);
        let keys = room_keys(&mut world, &alice);
        let mut alice = synced_before(&mut world, alice, locked, &[&bob]);
        world.sync(&bob);
        world.send(&bob, &chat, "Are you there?").unwrap();
        world.sync(&alice);
        let known = if locked {
            said(&[])
        } else {
            said(&[("bob", "Are you there?")])
        };
        assert_eq!(world.messages(&alice, &chat), known);

        take_room_keys(&mut world, &alice, keys);
        assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
        let talk = said(&[("alice", "Hello"), ("bob", "Hello Alice"), ("bob", "Are you there?")]);
        assert_eq!(world.messages(&alice, &chat), talk);
        assert_eq!(world.unread(&alice, &chat), 2);
        world.pass(MINUTE);
        world.sync(&bob);
        assert_eq!(world.progress(&bob, &chat), []);

        // That was once, and the next start asks for nothing.
        alice.network.take_calls();
        world.restart(&mut alice);
        world.sync(&alice);
        assert!(!alice.network.take_calls().contains(&Call::FillGap));
    }
}

/// The old phone never heard that Bob took a message back, nor of his new
/// settings. What his phone told the new one before the import was lost on
/// it, so that one asks for it.
#[test]
fn what_the_peer_told_before_the_import_it_tells_again() {
    for locked in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        let message = world.send(&bob, &chat, "Hello").unwrap();
        world.sync(&alice);
        world.recall(&bob, &chat, &message).unwrap();
        world.set_default(&bob, NEVER_SERVER, true);
        let rows = world.backup(&alice);
        let mut alice = synced_before(&mut world, alice, locked, &[&bob]);
        assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(0));
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
        world.sync_all(&[&bob, &alice]);
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", RECALLED)]));
        world.send(&alice, &chat, "Are you there?").unwrap();
        assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::PeerChoice)]);
    }
}

/// The user read some of the messages on the old phone. It does not matter
/// what the new one had of the chat before it took in the whole backup.
#[test]
fn what_the_user_had_not_read_is_unread_after_an_import() {
    #[derive(Clone, Copy, Debug)]
    enum Before {
        Nothing,
        Sync {
            locked: bool,
        },
        /// An import that ended after so many rows, and then the app was open.
        Import(usize),
    }
    // The first two come late, in front of what she wrote and saw meanwhile.
    let talk = || {
        let (mut world, alice, bob, chat) = talking();
        world.set_online(&bob, false);
        let [first, _] = ["1", "2"].map(|text| {
            world.pass(MINUTE);
            world.send(&bob, &chat, text).unwrap()
        });
        world.pass(MINUTE);
        let own = world.send(&alice, &chat, "Hello?").unwrap();
        world.mark_read_to(&alice, &chat, &own).unwrap();
        world.set_online(&bob, true);
        world.sync_all(&[&bob, &alice]);
        world.mark_read_to(&alice, &chat, &first).unwrap();
        for text in ["3", "4"] {
            world.pass(MINUTE);
            world.send(&bob, &chat, text).unwrap();
        }
        world.sync(&alice);
        assert_eq!(world.unread(&alice, &chat), 3);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        (world, alice, bob, chat)
    };
    let count = {
        let (mut world, alice, ..) = talk();
        world.backup(&alice).len()
    };
    let synced = [true, false].map(|locked| Before::Sync { locked });
    let ended = (0..=count).map(Before::Import);
    for before in [Before::Nothing].into_iter().chain(synced).chain(ended) {
        let (mut world, alice, bob, chat) = talk();
        let rows = world.backup(&alice);
        let keys = room_keys(&mut world, &alice);
        let mut alice = match before {
            Before::Nothing => world.blank_phone(alice, &[&bob]),
            Before::Sync { locked } => synced_before(&mut world, alice, locked, &[&bob]),
            Before::Import(rows_taken) => {
                let mut new = world.blank_phone(alice, &[&bob]);
                take_room_keys(&mut world, &new, keys.clone());
                world.import(&mut new, &rows[..rows_taken], ImportSource::File);
                new
            }
        };
        let here = world.archived(&alice, &chat);
        let is_unread = |message: &&MessageRecord| view::counts_as_unread(message) && body_of(message) != "1";
        let expected = here
            .iter()
            .filter(is_unread)
            .filter(|message| message.sender == bob.user);
        assert_eq!(world.unread(&alice, &chat), expected.count() as u32, "{before:?}");
        world.sync(&bob);
        world.send(&bob, &chat, "5").unwrap();
        world.sync(&alice);
        take_room_keys(&mut world, &alice, keys);
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync(&alice);
        let talk = [("bob", "1"), ("bob", "2"), ("alice", "Hello?")];
        let talk = [&talk[..], &["3", "4", "5"].map(|text| ("bob", text))].concat();
        assert_eq!(world.messages(&alice, &chat), said(&talk), "{before:?}");
        assert_eq!(world.unread(&alice, &chat), 4, "{before:?}");
    }
}

/// Bob says hello while his phone has no network, and Alice looks at the chat
/// meanwhile, when it did not have that yet, or later. Her phone never says
/// that it came.
fn talking_late(has_seen: bool) -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = talking();
    world.set_online(&bob, false);
    world.send(&bob, &chat, "Hello").unwrap();
    world.pass(MINUTE);
    world.send(&alice, &chat, "Hello?").unwrap();
    world.mark_read(&alice, &chat).unwrap();
    alice.network.hold(Call::SendToDevice);
    world.set_online(&bob, true);
    world.sync_all(&[&bob, &alice]);
    assert_eq!(
        world.messages(&alice, &chat),
        said(&[("bob", "Hello"), ("alice", "Hello?")])
    );
    if has_seen {
        world.mark_read(&alice, &chat).unwrap();
    }
    assert_eq!(world.unread(&alice, &chat), u32::from(!has_seen));
    (world, alice, bob, chat)
}

/// The room key of what the user of `phone` wrote last in `chat`.
fn own_room_key(world: &mut World, phone: &Phone, chat: &ConversationId) -> Vec<Value> {
    let (client, room) = (phone.client(), room_of(chat));
    let (_, event) = phone.network.copies_in(&room).pop().expect("it is on the server");
    let event = world.call(async move { client.event(&room, &event).await.unwrap() });
    let EventEncryption::Decrypted { room_key, .. } = event.encryption else {
        panic!("{event:?} opens");
    };
    let mut keys = room_keys(world, phone);
    keys.retain(|key| key["session_id"] == room_key.as_str());
    assert_eq!(keys.len(), 1);
    keys
}

/// The import ends in front of the message, and Bob's phone sends it to the
/// new one. The app has not run there before the import, or not synced, or it
/// has, and got what Alice wrote behind the message from the server.
#[test]
fn what_the_user_has_seen_is_no_news_when_it_comes_again() {
    #[derive(Clone, Copy)]
    enum First {
        Import,
        Start,
        Sync,
    }
    let firsts = [First::Import, First::Start, First::Sync];
    for (first, has_seen) in firsts.into_iter().flat_map(|first| [(first, false), (first, true)]) {
        let (mut world, alice, bob, chat) = talking_late(has_seen);
        let rows = world.backup(&alice);
        let is_message = |row: &ArchiveRow| matches!(row, ArchiveRow::Message(message) if !message.is_note());
        let end = rows.iter().position(is_message).expect("the message");
        let (rows, from) = (&rows[..end], ImportSource::File);
        let own_key = own_room_key(&mut world, &alice, &chat);
        let alice = if let First::Import = first {
            let disk = Arc::default();
            world.import_to(&disk, rows, from);
            world.replace_phone(alice, disk.copy(), &[])
        } else {
            let mut alice = match first {
                First::Sync => synced_before(&mut world, alice, false, &[]),
                _ => world.blank_phone(alice, &[]),
            };
            if let First::Sync = first {
                take_room_keys(&mut world, &alice, own_key);
                world.run();
            }
            world.import(&mut alice, rows, from);
            alice
        };
        world.sync(&alice);
        let own = match first {
            First::Sync => said(&[("alice", "Hello?")]),
            _ => Vec::new(),
        };
        assert_eq!(world.messages(&alice, &chat), own);
        bob.identity.devices_changed(&alice.user);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        assert_eq!(world.messages(&alice, &chat), [said(&[("bob", "Hello")]), own].concat());
        assert_eq!(world.unread(&alice, &chat), u32::from(!has_seen));
    }
}

/// The new phone had it before the import, from Bob's or from the server.
#[test]
fn what_the_user_has_seen_on_the_new_phone_is_not_unread_after_an_import() {
    for from_bob in [false, true] {
        let (mut world, alice, bob, chat) = talking_late(false);
        let rows = world.backup(&alice);
        let keys = room_keys(&mut world, &alice);
        let mut alice = synced_before(&mut world, alice, false, &[]);
        if from_bob {
            bob.identity.devices_changed(&alice.user);
            world.pass(MINUTE);
            world.sync_all(&[&bob, &alice]);
        } else {
            take_room_keys(&mut world, &alice, keys);
        }
        assert_eq!(world.unread(&alice, &chat), u32::from(from_bob));
        world.mark_read(&alice, &chat).unwrap();
        world.import(&mut alice, &rows, ImportSource::File);
        assert_eq!(
            world.messages(&alice, &chat),
            said(&[("bob", "Hello"), ("alice", "Hello?")])
        );
        assert_eq!(world.unread(&alice, &chat), 0);
    }
}

/// The server has it: Bob gets it anyway.
#[test]
fn what_the_old_phone_sent_after_the_backup_does_not_wait_for_the_user() {
    for locked in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        world.set_online(&alice, false);
        world.send(&alice, &chat, "Hello").unwrap();
        let rows = world.backup(&alice);
        world.set_online(&alice, true);
        let keys = room_keys(&mut world, &alice);
        let mut alice = synced_before(&mut world, alice, locked, &[&bob]);
        take_room_keys(&mut world, &alice, keys);
        assert_eq!(world.import(&mut alice, &rows, ImportSource::File), unsent(1));
        assert_eq!(world.progress(&alice, &chat), [Progress::Sent]);
    }
}

/// The server is asked once for what a sync brought before the import, which
/// is also what the old phone still had to ask for. In a chat with an account
/// that the user blocked, that waits until it is unblocked. When the first
/// sync comes after the
/// import, it says itself what it leaves out. A phone that found the chat
/// before the import, and with it the peer, has asked by then, and once more
/// when it had the room keys.
#[test]
fn a_phone_looks_back_once_after_an_import() {
    let asked = |phone: &Phone| {
        let calls = phone.network.take_calls().into_iter();
        calls.filter(|call| *call == Call::FillGap).count()
    };
    let all = [
        (false, Some(true), [0, 1, 0, 0]),
        (true, Some(true), [0, 0, 1, 0]),
        (false, Some(false), [2, 1, 0, 0]),
        // The server says from the first sync on whom the user blocked.
        (true, Some(false), [0, 0, 1, 0]),
        (false, None, [0, 1, 0, 0]),
    ];
    for (blocked, locked, expected) in all {
        let (mut world, alice, bob, chat) = talking();
        let _answer = alice.network.hold(Call::FillGap);
        for n in 0..=TIMELINE_LIMIT {
            world.send(&bob, &chat, &n.to_string()).unwrap();
        }
        world.sync(&alice);
        if blocked {
            world.block(&alice, &bob.user).unwrap();
        }
        let rows = world.backup(&alice);
        let keys = room_keys(&mut world, &alice);
        let mut alice = match locked {
            Some(locked) => synced_before(&mut world, alice, locked, &[&bob]),
            None => world.blank_phone(alice, &[&bob]),
        };
        take_room_keys(&mut world, &alice, keys);
        let mut counts = vec![asked(&alice)];
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync(&alice);
        counts.push(asked(&alice));
        world.unblock(&alice, &bob.user).unwrap();
        world.sync(&alice);
        counts.push(asked(&alice));
        world.restart(&mut alice);
        world.sync(&alice);
        counts.push(asked(&alice));
        assert_eq!(counts, expected, "blocked: {blocked}, locked: {locked:?}");
    }
}

#[test]
fn what_a_later_version_of_the_app_wrote_stays_out_and_stays_there() {
    let (mut world, alice, others) = one_of_each();
    let others: Vec<_> = others.iter().collect();
    let rows = world.backup(&alice);
    let mut changed = rows.clone();
    for row in &mut changed {
        match row {
            // The key says how a message came.
            ArchiveRow::Record { key, .. } if key.starts_with("in/") => key.push_str("-2"),
            ArchiveRow::Record { value, .. } => *value = b"{\"v\":2}".to_vec(),
            ArchiveRow::Conversation(chat) => chat.data = json!({ "v": 2 }),
            _ => {}
        }
    }
    // Neither does this version know what is under another key than its own.
    let own_key = ["block/", "invite/", "known/", "later/", "leaving/", "request/"];
    let elsewhere = rows.iter().cloned().filter_map(|row| match row {
        ArchiveRow::Record { module, key, value } => {
            let key = own_key
                .iter()
                .any(|kind| key.starts_with(kind))
                .then(|| format!("{key}-2"))?;
            Some(ArchiveRow::Record { module, key, value })
        }
        _ => None,
    });
    changed.splice(0..0, elsewhere);
    let unknown = ArchiveRow::Record {
        module: "dm".to_owned(),
        key: "later-version/1".to_owned(),
        value: Vec::new(),
    };
    changed.insert(0, unknown);
    let of_module = |row: &&ArchiveRow| matches!(row, ArchiveRow::Record { .. } | ArchiveRow::Conversation(_));
    let count = changed.iter().filter(of_module).count() as u64;

    // A phone that has nothing takes none of it.
    let mut alice = world.blank_phone(alice, &others);
    let nothing = |skipped| ModuleImported { skipped, unsent: 0 };
    assert_eq!(world.import(&mut alice, &changed, ImportSource::File), nothing(count));
    assert_eq!(world.kept(&alice, ""), Vec::<String>::new());
    assert_eq!(alice.chats(), []);
    // One that has the chats goes on with what it has.
    world.import(&mut alice, &rows, ImportSource::File);
    let before = world.backup(&alice);
    assert_eq!(world.import(&mut alice, &changed, ImportSource::File), nothing(count));
    assert_eq!(world.backup(&alice), before);

    // The other way round, the later version finds what it left.
    let mut alice = world.blank_phone(alice, &others);
    world.close(&mut alice);
    archive(&mut world, &alice, changed.clone());
    world.import(&mut alice, &rows, ImportSource::File);
    let kept = world.backup(&alice);
    for row in changed.iter().filter(of_module).skip(1) {
        assert!(kept.contains(row), "{row:?}");
    }
    assert_eq!(alice.chats(), []);
}

#[test]
fn messages_whose_state_the_phone_cannot_read_wait_for_the_user() {
    // The phone may have the chat already.
    for (from, has_chat) in [(ImportSource::File, false), (ImportSource::OldPhone, true)] {
        let (mut world, alice, bob, chat) = talking();
        world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&bob, &alice]);
        let before = world.backup(&alice);
        world.set_default(&bob, NEVER_SERVER, true);
        world.sync_all(&[&alice, &bob]);
        world.send(&alice, &chat, "Are you there?").unwrap();
        let mut rows = world.backup(&alice);
        for row in &mut rows {
            if let ArchiveRow::Record { key, value, .. } = row
                && key.starts_with("delivery/")
            {
                *value = b"{\"v\":2}".to_vec();
            }
        }
        // Nobody vouches for this one, and it does not go again.
        let mut unproven = world.archived(&alice, &chat).remove(0);
        unproven.id = MessageId::new("00000000-0000-4000-8000-000000000000");
        assert!(unproven.mark_from_old_backup());
        rows.push(ArchiveRow::Message(unproven));
        let mut alice = world.blank_phone(alice, &[&bob]);
        if has_chat {
            world.import(&mut alice, &before, from);
        }
        let skipped = ModuleImported { skipped: 1, unsent: 0 };
        assert_eq!(world.import(&mut alice, &rows, from), skipped);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.progress(&alice, &chat), [FROM_BACKUP]);
        let talk = said(&[("alice", "Hello"), ("alice", "Hello"), ("alice", "Are you there?")]);
        assert_eq!(world.messages(&alice, &chat), talk);
    }
}
