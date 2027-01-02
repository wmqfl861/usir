// SPDX-License-Identifier: AGPL-3.0-only

//! A new phone that has only what the server has. Who the peer of a chat is
//! says the record that the phone before it sealed there. Where that is gone,
//! or is not what this account wrote for this room, nothing goes to anybody
//! before the user says who it is.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use usir_dm::codes;
use usir_dm::delivery::MSG;
use usir_dm::engine::{ChatAlert, ChatState, Progress, Registered, WaitsFor};
use usir_dm::events::{MARKER, PEER_RECORD, PEER_RECORD_CTX, REQUEST, chat_room};
use usir_types::archive::{ArchiveRow, ImportSource};
use usir_types::identity::IdentityProvider;
use usir_types::matrix::{EventEncryption, KeyRule, MatrixGateway, RoomEvent, SyncItem};
use usir_types::{Clock, ConversationId, CryptoGateway, ErrorKind, EventId, RoomId, UserId, UsirError};

use crate::network::{Call, Fault};
use crate::peers::{key_phone, rotate};
use crate::requests::ask_twice;
use crate::trust::message;
use crate::world::{Phone, World, note_of, room_of, said, start, start_with, talking, written};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The user of `old` logs in on a new phone, which has the record key of the
/// account but no backup, and syncs.
pub fn restored(world: &mut World, old: Phone, others: &[&Phone]) -> Phone {
    let new = world.blank_phone(old, others);
    world.sync(&new);
    new
}

/// Bob's phone has not heard that Alice accepted its request, and sends it to
/// her new phone as well. It is there before the chat is.
#[test]
fn nothing_stays_of_a_request_for_a_chat_that_the_server_brought() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&bob, start_with(&alice.user, "Hello")).unwrap();
    world.sync(&alice);
    world.accept(&alice, &chat).unwrap();
    let alice = world.locked_phone(alice, &[&bob]);
    world.sync(&alice);
    // The chat does not show before the record key is there.
    assert_eq!(alice.state(&chat), None);
    assert!(!world.keeps(&alice, "Hello"));
    world.give_record_key(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    assert!(!world.keeps(&alice, "Hello"));
}

/// What a dishonest server gives for the peer record of a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Harm {
    /// Nothing.
    Deleted,
    /// The record with another character in it.
    Changed,
    /// The one of another chat of this account.
    Moved,
    /// The one that the peer's account has for the same room.
    OfThePeer,
}

impl Harm {
    const ALL: [Self; 4] = [Self::Deleted, Self::Changed, Self::Moved, Self::OfThePeer];

    /// The server of `phone` does that to the record of `chat`. `another` is
    /// a chat of the same phone, and `peer` the phone of the peer.
    fn harm(self, world: &mut World, phone: &Phone, chat: &ConversationId, another: &ConversationId, peer: &Phone) {
        let record = match self {
            Self::Deleted => None,
            Self::Changed => {
                let mut record = world.server_record(phone, chat).unwrap();
                let sealed = record["ciphertext"].as_str().unwrap();
                let first = if sealed.starts_with('A') { "B" } else { "A" };
                record["ciphertext"] = format!("{first}{}", &sealed[1..]).into();
                Some(record)
            }
            Self::Moved => world.server_record(phone, another),
            Self::OfThePeer => world.server_record(peer, chat),
        };
        put_record(world, &phone.user, chat, record);
    }
}

/// What the server has as the peer record of the chat, from now on.
pub fn put_record(world: &World, user: &UserId, chat: &ConversationId, record: Option<Value>) {
    let room = room_of(chat);
    world
        .server
        .set_room_account_data(user, &room, PEER_RECORD, record)
        .unwrap();
}

/// Seals `record` as the phone does it for the room of `chat`.
fn seal(world: &mut World, phone: &Phone, chat: &ConversationId, record: Value) -> Value {
    let (identity, room) = (phone.identity.clone(), room_of(chat));
    world.call(async move { identity.seal(PEER_RECORD_CTX, &room, &record).await.unwrap() })
}

fn alerts(phone: &Phone, chat: &ConversationId) -> Vec<ChatAlert> {
    phone.view(chat).expect("the chat").alerts
}

/// Nothing left the phone for the chat since the last time, and nobody gets a
/// room key.
#[track_caller]
fn assert_silent(phone: &Phone, chat: &ConversationId) {
    let room = room_of(chat);
    let is_there = |(_, content): &(String, Value)| content["room_id"] == room.as_str();
    let told: Vec<_> = phone.network.take_to_devices().into_iter().filter(is_there).collect();
    assert_eq!(told, []);
    let posts = phone.network.take_posts().into_iter();
    assert_eq!(posts.filter(|(posted, _)| *posted == room).collect::<Vec<_>>(), []);
    assert_eq!(phone.client().key_rule(&room), None);
}

#[test]
fn chats_go_on_by_their_records() {
    // Either of the two can be the one that asked.
    for has_asked in [true, false] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = match has_asked {
            true => world.chat(&alice, &bob),
            false => world.chat(&bob, &alice),
        };
        let registered = world.registered(&alice, &chat);
        let record = world.server_record(&alice, &chat);
        let alice = restored(&mut world, alice, &[&bob]);
        let view = alice.view(&chat).unwrap();
        assert_eq!(view.peer.as_ref(), Some(&bob.user));
        assert_eq!((view.state, view.alerts), (ChatState::Active, Vec::new()));
        assert_eq!(world.registered(&alice, &chat), registered);

        world.send(&alice, &chat, "I have a new phone").unwrap();
        world.sync(&bob);
        world.send(&bob, &chat, "So I see").unwrap();
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
        let talk = said(&[("alice", "I have a new phone"), ("bob", "So I see")]);
        for phone in [&alice, &bob] {
            assert_eq!(world.messages(phone, &chat), talk);
            assert_eq!(world.progress(phone, &chat), []);
        }
        assert_eq!(world.server_record(&alice, &chat), record, "there was nothing to write");
    }
}

#[test]
fn every_chat_comes_back_as_far_as_it_came() {
    let mut world = World::new();
    let alice = world.phone("alice");
    let names = ["bob", "carol", "dave", "erin", "frank"];
    let others = names.map(|name| world.phone(name));
    let [bob, carol, dave, erin, frank] = &others;
    // Bob has not answered yet, Carol declined, and Dave left. Erin deleted
    // the chat that Alice asked for, and Frank waits for an answer of hers.
    let asked = world.request(&alice, bob);
    let declined = world.request(&alice, carol);
    world.decline(carol, &declined).unwrap();
    let left = world.chat(dave, &alice);
    world.delete(dave, &left).unwrap();
    let over = world.chat(&alice, erin);
    world.delete(erin, &over).unwrap();
    let waits = world.start(frank, start_with(&alice.user, "It is Frank")).unwrap();
    world.sync_all(&[bob, carol, dave, erin, frank, &alice]);

    let alice = restored(&mut world, alice, &others.each_ref());
    let expected = [
        (&asked, ChatState::Requested),
        (&declined, ChatState::PeerLeft),
        (&left, ChatState::PeerLeft),
        (&over, ChatState::PeerLeft),
    ];
    for (chat, state) in expected {
        assert_eq!(alice.state(chat), Some(state), "{chat}");
        assert_eq!(alerts(&alice, chat), [], "{chat}");
        assert_eq!(world.messages(&alice, chat), []);
    }
    // What Frank asked goes to the new phone as well.
    world.sync_all(&[frank, &alice]);
    assert_eq!(alice.state(&waits), Some(ChatState::Incoming));
    assert_eq!(note_of(&alice.view(&waits).unwrap()), Some("It is Frank"));
    assert_eq!(alice.chats().len(), 5);

    // Bob can still accept.
    world.accept(bob, &asked).unwrap();
    world.sync(&alice);
    assert_eq!(alice.state(&asked), Some(ChatState::Active));
    world.send(&alice, &asked, "There you are").unwrap();
    world.sync(bob);
    assert_eq!(world.messages(bob, &asked), said(&[("alice", "There you are")]));
}

#[test]
fn an_identity_that_the_record_does_not_name_gets_nothing() {
    for has_asked in [true, false] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = match has_asked {
            true => world.chat(&alice, &bob),
            false => world.chat(&bob, &alice),
        };
        let genuine = world.master_key(&bob.user);
        let impostor = Arc::new(world.server.replace_identity(&bob.user).unwrap());
        let alice = restored(&mut world, alice, &[]);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
        world.send(&alice, &chat, "Are you there?").unwrap();
        world.write(&impostor, &chat, &alice.user, MSG, message("I am Bob", 1));
        world.sync(&alice);
        world.pass(DAY);
        world.sync(&alice);
        assert_eq!(alice.network.take_posts(), []);
        assert_eq!(alice.network.take_to_devices(), []);
        assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::PeerIdentity)]);
        assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Are you there?")]));
        let rule = KeyRule::Direct {
            peer: bob.user.clone(),
            master_key: genuine.clone(),
        };
        assert_eq!(alice.client().key_rule(&room_of(&chat)), Some(rule));
        assert_eq!(world.registered(&alice, &chat), Some(genuine));
    }
}

/// The new phone looked for a phone of the identity in the record before it
/// heard that the account has another one. There was none, so the next look was
/// far off when the user confirmed the other one.
#[test]
fn a_message_goes_to_a_confirmed_identity_at_once() {
    let (mut world, alice, bob, chat) = talking();
    world.reset_identity(&bob.client());
    let alice = world.blank_phone(alice, &[&bob]);
    let check = alice.network.hold(Call::CheckContact);
    world.sync(&alice);
    check.open();
    world.run();
    assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
    world.send(&alice, &chat, "Are you there?").unwrap();
    assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::PeerIdentity)]);
    world.confirm(&alice, &bob.user);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
}

#[test]
fn what_waited_for_the_confirmation_shows_at_once() {
    for has_left in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let impostor = Arc::new(world.server.replace_identity(&bob.user).unwrap());
        world.log_out(&bob.client());
        let alice = world.blank_phone(alice, &[]);
        let check = alice.network.hold(Call::CheckContact);
        world.sync(&alice);
        world.write(&impostor, &chat, &alice.user, MSG, message("I am Bob", 1));
        if has_left {
            let (impostor, room) = (impostor.clone(), room_of(&chat));
            world.call(async move { impostor.leave(&room).await.unwrap() });
        }
        world.sync(&alice);
        check.open();
        world.run();
        assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
        assert_eq!(world.messages(&alice, &chat), []);
        world.confirm(&alice, &bob.user);
        let shown = world.messages(&alice, &chat);
        assert_eq!(shown, said(&[("bob", "I am Bob")]), "{has_left}");
    }
}

#[test]
fn without_its_record_a_chat_does_nothing_before_the_user_confirmed_the_peer() {
    for (harm, has_asked) in Harm::ALL.into_iter().flat_map(|harm| [(harm, true), (harm, false)]) {
        let mut world = World::new();
        let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
        let chat = match has_asked {
            true => world.chat(&alice, &bob),
            false => world.chat(&bob, &alice),
        };
        let another = world.chat(&alice, &carol);
        world.set_never_server(&bob, &chat, Some(false)).unwrap();
        harm.harm(&mut world, &alice, &chat, &another, &bob);
        let harmed = world.server_record(&alice, &chat);

        let alice = restored(&mut world, alice, &[&bob, &carol]);
        assert_eq!(alerts(&alice, &another), [], "the record of that one is fine");
        let view = alice.view(&chat).unwrap();
        assert_eq!(view.peer.as_ref(), Some(&bob.user), "{harm:?}");
        assert_eq!(view.alerts, [ChatAlert::PeerUnconfirmed], "{harm:?}");
        assert_eq!(view.state, ChatState::Active);
        world.send(&alice, &chat, "Are you there?").unwrap();
        world.sync(&bob);
        world.send(&bob, &chat, "Where have you been?").unwrap();
        world.sync(&alice);
        world.pass(DAY);
        world.sync(&alice);
        assert_silent(&alice, &chat);
        assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::PeerIdentity)]);
        assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Are you there?")]));
        assert_eq!(world.messages(&bob, &chat), said(&[("bob", "Where have you been?")]));
        assert_eq!(world.server_record(&alice, &chat), harmed);
        assert_eq!(world.registered(&alice, &chat), None);

        world.confirm(&alice, &bob.user);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        assert_eq!(alerts(&alice, &chat), []);
        for phone in [&alice, &bob] {
            let mut talk = world.messages(phone, &chat);
            talk.sort();
            let both = [("alice", "Are you there?"), ("bob", "Where have you been?")];
            assert_eq!(talk, said(&both), "{harm:?}");
            assert_eq!(world.progress(phone, &chat), []);
        }
        let genuine = world.master_key(&bob.user);
        assert_eq!(world.registered(&alice, &chat), Some(genuine.clone()));
        let record = world.peer_record(&alice, &chat).unwrap();
        assert_eq!(record["peer_master_key"], written(&genuine));
        assert_eq!(record["source"], "confirmed");
    }
}

/// The server learns nothing but that a phone of this account reads what
/// belongs to the account, and asks for the peer once.
#[test]
fn a_chat_without_its_record_asks_the_server_for_nothing_else() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&bob, &chat, "Hello").unwrap();
    put_record(&world, &alice.user, &chat, None);
    let mut alice = restored(&mut world, alice, &[&bob]);
    let mut calls = alice.network.take_calls();
    calls.sort();
    let expected = [Call::CheckContact, Call::CompleteMembers, Call::ReadRecord];
    assert_eq!(calls, expected);
    world.send(&bob, &chat, "Are you there?").unwrap();
    world.sync(&alice);
    let _open = world.show(&alice, &chat);
    world.mark_read(&alice, &chat).unwrap();
    world.pass(MINUTE);
    assert_eq!(alice.network.take_calls(), []);
    // The record may be there again.
    world.restart(&mut alice);
    world.pass(MINUTE);
    assert_eq!(alice.network.take_calls(), [Call::ReadRecord]);
    assert_silent(&alice, &chat);
}

#[test]
fn every_new_phone_asks_until_the_user_confirmed_the_peer() {
    for harm in Harm::ALL {
        let (mut world, alice, bob, chat) = talking();
        let carol = world.phone("carol");
        let another = world.chat(&alice, &carol);
        harm.harm(&mut world, &alice, &chat, &another, &bob);
        let mut alice = restored(&mut world, alice, &[]);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);
        world.restart(&mut alice);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);

        let mut alice = restored(&mut world, alice, &[]);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed], "{harm:?}");
        world.pass(DAY);
        world.restart(&mut alice);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);
        world.confirm(&alice, &bob.user);
        assert_eq!(alerts(&alice, &chat), []);

        let alice = restored(&mut world, alice, &[]);
        assert_eq!(alerts(&alice, &chat), [], "{harm:?}");
        assert_eq!(world.registered(&alice, &chat), Some(world.master_key(&bob.user)));
    }
}

/// The operator of a server adds an account to the room of `chat`, which
/// calls itself like Bob.
fn add_mallory(world: &mut World, chat: &ConversationId) -> UserId {
    let user = world.device("mallory").session().unwrap().user_id;
    world.server.set_global_name(&user, Some("Bob")).unwrap();
    world.server.force_join(&room_of(chat), &user).unwrap();
    user
}

fn others(phone: &Phone, chat: &ConversationId) -> BTreeSet<UserId> {
    let others = phone.view(chat).expect("the chat").others;
    others.into_iter().map(|other| other.user_id).collect()
}

#[test]
fn with_several_others_in_a_room_of_this_account_the_user_says_who_the_peer_is() {
    let (mut world, alice, bob, chat) = talking();
    let mallory = add_mallory(&mut world, &chat);
    let carol = world.phone("carol");
    put_record(&world, &alice.user, &chat, None);
    let mut alice = restored(&mut world, alice, &[&bob]);
    let both = BTreeSet::from([bob.user.clone(), mallory.clone()]);
    alice.network.take_calls();
    for _ in 0..2 {
        let view = alice.view(&chat).unwrap();
        assert_eq!((view.peer, view.state), (None, ChatState::Active));
        assert_eq!(view.alerts, [ChatAlert::PeerChoiceNeeded]);
        assert_eq!(others(&alice, &chat), both);
        world.send(&alice, &chat, "Are you there?").unwrap();
        world.sync(&bob);
        world.send(&bob, &chat, "Where have you been?").unwrap();
        world.sync(&alice);
        world.pass(DAY);
        assert_silent(&alice, &chat);
        assert!(!alice.network.take_calls().contains(&Call::CheckContact));
        for progress in world.progress(&alice, &chat) {
            assert_eq!(progress, Progress::Waits(WaitsFor::PeerIdentity));
        }
        world.restart(&mut alice);
    }

    // Nobody but one of the two.
    for user in [&alice.user, &carol.user] {
        let error = world.choose(&alice, &chat, user).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
    }
    assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerChoiceNeeded]);
    world.choose(&alice, &chat, &bob.user).unwrap();
    let view = alice.view(&chat).unwrap();
    assert_eq!(view.peer.as_ref(), Some(&bob.user));
    assert_eq!(view.alerts, [ChatAlert::ExtraAccount]);
    assert_eq!(others(&alice, &chat), BTreeSet::from([mallory]));
    let error = world.choose(&alice, &chat, &bob.user).unwrap_err();
    assert_eq!(error.code, codes::WRONG_STATE);
    let registered = world.master_key(&bob.user);
    let rule = KeyRule::Direct {
        peer: bob.user.clone(),
        master_key: registered.clone(),
    };
    assert_eq!(alice.client().key_rule(&room_of(&chat)), Some(rule));
    world.pass(MINUTE);
    world.sync_all(&[&bob, &alice]);
    world.pass(MINUTE);
    world.sync_all(&[&bob, &alice]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat).len(), 4);
        assert_eq!(world.progress(phone, &chat), []);
    }

    // The next phone knows it.
    let alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::ExtraAccount]);
    assert_eq!(world.registered(&alice, &chat), Some(registered));
}

#[test]
fn in_a_room_of_another_account_only_that_one_can_be_the_peer() {
    for (has_left, names_mallory) in [(false, false), (true, false), (false, true)] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.chat(&bob, &alice);
        let mallory = add_mallory(&mut world, &chat);
        // Not even a record of this account can make it somebody else.
        let mut record = world.peer_record(&alice, &chat).unwrap();
        record["peer"] = mallory.as_str().into();
        let sealed = seal(&mut world, &alice, &chat, record);
        let there = names_mallory.then_some(sealed);
        put_record(&world, &alice.user, &chat, there.clone());
        if has_left {
            world.delete(&bob, &chat).unwrap();
        }
        let alice = restored(&mut world, alice, &[&bob]);
        put_record(&world, &alice.user, &chat, there);
        world.sync(&alice);
        let view = alice.view(&chat).unwrap();
        assert_eq!(view.peer.as_ref(), Some(&bob.user));
        assert_eq!(view.alerts, [ChatAlert::ExtraAccount, ChatAlert::PeerUnconfirmed]);
        let state = if has_left {
            ChatState::PeerLeft
        } else {
            ChatState::Active
        };
        assert_eq!(view.state, state);
        for user in [&bob.user, &mallory] {
            let error = world.choose(&alice, &chat, user).unwrap_err();
            assert_eq!(error.code, codes::WRONG_STATE);
        }
        // The page on which the user confirms him looks him up.
        world.check_elsewhere(&alice, &bob.user);
        world.confirm(&alice, &bob.user);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::ExtraAccount]);
        assert_eq!(world.registered(&alice, &chat), Some(world.master_key(&bob.user)));
    }
}

#[test]
fn the_peer_that_the_user_chooses_may_have_left_and_must_have_an_identity() {
    let (mut world, alice, bob, chat) = talking();
    let mallory = add_mallory(&mut world, &chat);
    let server = world.server.clone();
    let nobody = world.call(async move { server.logged_in_client("nobody").await });
    let nobody = nobody.session().unwrap().user_id;
    world.server.force_join(&room_of(&chat), &nobody).unwrap();
    world.delete(&bob, &chat).unwrap();
    put_record(&world, &alice.user, &chat, None);
    let alice = restored(&mut world, alice, &[]);
    let all = BTreeSet::from([bob.user.clone(), mallory.clone(), nobody.clone()]);
    assert_eq!(others(&alice, &chat), all);
    let error = world.choose(&alice, &chat, &nobody).unwrap_err();
    assert_eq!(error.code, codes::PEER_UNAVAILABLE);
    let refused = Fault::Refused(UsirError::network("no way there"));
    alice.network.fault(Call::CheckContact, refused.clone());
    let error = world.choose(&alice, &chat, &bob.user).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    alice.network.clear_faults();
    assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerChoiceNeeded]);

    world.choose(&alice, &chat, &bob.user).unwrap();
    let view = alice.view(&chat).unwrap();
    assert_eq!((view.peer.as_ref(), view.state), (Some(&bob.user), ChatState::PeerLeft));
    assert_eq!(view.alerts, [ChatAlert::ExtraAccount]);
    assert_eq!(others(&alice, &chat), BTreeSet::from([mallory, nobody]));
}

/// Bob has not answered yet, and somebody else is in the room.
#[test]
fn the_peer_that_the_user_chooses_may_not_have_joined_yet() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let mallory = add_mallory(&mut world, &chat);
    put_record(&world, &alice.user, &chat, None);
    let alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Active), "Mallory may be the peer");
    world.choose(&alice, &chat, &bob.user).unwrap();
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    assert_eq!(others(&alice, &chat), BTreeSet::from([mallory]));
    world.accept(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

/// The user chose an account that they have another chat with, which goes by
/// an identity already and hides the address.
#[test]
fn the_peer_that_the_user_chooses_is_the_one_of_other_chats() {
    for (is_key_identity, is_swapped, alert) in [
        (false, false, None),
        (false, true, Some(ChatAlert::IdentityChanged)),
        (true, true, Some(ChatAlert::IdentityUpdating)),
    ] {
        let mut world = World::new();
        let alice = world.phone("alice");
        let bob = if is_key_identity {
            key_phone(&mut world)
        } else {
            world.phone("bob")
        };
        let known = world.chat(&alice, &bob);
        world.delete(&bob, &known).unwrap();
        world.sync(&alice);
        let chat = world.chat(&alice, &bob);
        let genuine = world.master_key(&bob.user);
        add_mallory(&mut world, &chat);
        put_record(&world, &alice.user, &chat, None);
        if is_swapped {
            world.server.replace_identity(&bob.user).unwrap();
        }
        let alice = restored(&mut world, alice, &[]);
        world.set_hide_ip(&alice, &known, Some(true)).unwrap();
        world.choose(&alice, &chat, &bob.user).unwrap();
        let settings = alice.view(&chat).unwrap().settings;
        assert_eq!((settings.hide_ip, settings.hide_ip_on), (Some(true), true));
        assert_eq!(world.registered(&alice, &chat), Some(genuine));
        let expected: Vec<_> = [Some(ChatAlert::ExtraAccount), alert].into_iter().flatten().collect();
        assert_eq!(alerts(&alice, &chat), expected);
    }
}

/// What fails its check when the user chooses it is not registered. Later the
/// user confirms what they see then.
#[test]
fn the_peer_that_the_user_chooses_has_to_pass_its_check() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    add_mallory(&mut world, &chat);
    put_record(&world, &alice.user, &chat, None);
    let genuine = world.identities.declaration(&bob.user);
    world.identities.set_declaration(&bob.user, None);
    let alice = restored(&mut world, alice, &[]);
    world.choose(&alice, &chat, &bob.user).unwrap();
    assert_eq!(world.registered(&alice, &chat), None);
    let refused = [ChatAlert::ExtraAccount, ChatAlert::IdentityRefused];
    assert_eq!(alerts(&alice, &chat), refused);

    world.identities.set_declaration(&bob.user, genuine);
    world.check_peer(&alice, &chat).unwrap();
    world.pass(DAY);
    let asks = [ChatAlert::ExtraAccount, ChatAlert::PeerUnconfirmed];
    assert_eq!(alerts(&alice, &chat), asks);
    world.confirm(&alice, &bob.user);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::ExtraAccount]);
}

#[test]
fn chats_show_once_the_record_key_is_there() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let chats = [(world.chat(&alice, &bob), &bob), (world.chat(&carol, &alice), &carol)];
    let mut alice = world.locked_phone(alice, &[&bob, &carol]);
    world.sync(&alice);
    for _ in 0..2 {
        assert_eq!(alice.chats(), []);
        assert_eq!(world.kept(&alice, "found/").len(), 2);
        for (_, peer) in &chats {
            // Nobody can say yet which identity the user knows.
            assert_eq!(world.goes_by(&alice, &peer.user), Registered::Lost);
            let error = world.start(&alice, start(&peer.user)).unwrap_err();
            assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
        }
        world.pass(DAY);
        world.restart(&mut alice);
    }
    world.give_record_key(&alice);
    for (chat, peer) in &chats {
        assert_eq!(alerts(&alice, chat), []);
        assert_eq!(world.registered(&alice, chat), Some(world.master_key(&peer.user)));
        assert_eq!(world.start(&alice, start(&peer.user)).as_ref(), Ok(chat));
    }
    assert_eq!(world.kept(&alice, "found/"), Vec::<String>::new());
}

/// The first sync brings the requests together with the chats, and nobody can
/// say before its end who is a stranger.
#[test]
fn requests_of_the_first_sync_wait_for_what_the_records_say() {
    for is_new in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let carol = world.phone("carol");
        world.delete(&bob, &chat).unwrap();
        let known = world.master_key(&bob.user);
        if is_new {
            world.start_over(&bob);
        }
        let alice = world.locked_phone(alice, &[&bob]);
        let of_carol = world.start(&carol, start(&alice.user)).unwrap();
        let of_bob = world.start(&bob, start(&alice.user)).unwrap();
        world.sync(&alice);
        assert_eq!(alerts(&alice, &of_carol), []);
        assert_eq!(alerts(&alice, &of_bob), [ChatAlert::PeerUnconfirmed]);
        let error = world.accept(&alice, &of_bob).unwrap_err();
        assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);

        world.give_record_key(&alice);
        for chat in [&chat, &of_bob] {
            let expected = is_new.then_some(ChatAlert::IdentityChanged);
            assert_eq!(alerts(&alice, chat), Vec::from_iter(expected));
            assert_eq!(world.registered(&alice, chat), Some(known.clone()));
        }
        world.accept(&alice, &of_carol).unwrap();
        assert_eq!(world.accept(&alice, &of_bob).is_err(), is_new);
    }
}

/// The account that asks can be the one that the user has to confirm for
/// another chat, and then what a third one says of it is not enough.
#[test]
fn a_request_goes_by_no_record_as_long_as_one_is_missing() {
    for (locked, has_backup) in [(false, false), (true, false), (true, true)] {
        let (mut world, alice, bob, known) = talking();
        world.delete(&bob, &known).unwrap();
        world.sync(&alice);
        let rows = world.backup(&alice);
        let lost = world.chat(&bob, &alice);
        put_record(&world, &alice.user, &lost, None);
        world.delete(&bob, &lost).unwrap();
        let mut alice = match locked {
            true => world.locked_phone(alice, &[&bob]),
            false => world.blank_phone(alice, &[&bob]),
        };
        if has_backup {
            world.import(&mut alice, &rows, ImportSource::File);
        }
        let asked = world.request(&bob, &alice);
        if locked {
            assert_eq!(alerts(&alice, &asked), [ChatAlert::PeerUnconfirmed]);
            world.give_record_key(&alice);
        }
        assert_eq!(alerts(&alice, &known), []);
        for chat in [&lost, &asked] {
            assert_eq!(
                alerts(&alice, chat),
                [ChatAlert::PeerUnconfirmed],
                "{locked} {has_backup}"
            );
        }
        let error = world.accept(&alice, &asked).unwrap_err();
        assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
        world.confirm(&alice, &bob.user);
        for chat in [&known, &lost, &asked] {
            assert_eq!(alerts(&alice, chat), []);
        }
        world.accept(&alice, &asked).unwrap();
    }
}

/// As long as the server does not say who is in the room of such a chat, the
/// user can have had it with anybody.
#[test]
fn a_chat_whose_members_nobody_tells_can_be_with_anybody() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    world.chat(&alice, &bob);
    let alice = world.locked_phone(alice, &[&bob]);
    alice.network.set_unreadable(true);
    for _ in 0..2 {
        world.sync(&alice);
        assert_eq!(world.kept(&alice, "found/").len(), 1);
        for peer in [&bob, &carol] {
            assert_eq!(world.goes_by(&alice, &peer.user), Registered::Lost);
        }
    }
    alice.network.set_unreadable(false);
    world.sync(&alice);
    assert_eq!(world.goes_by(&alice, &bob.user), Registered::Lost);
    assert_eq!(world.goes_by(&alice, &carol.user), Registered::Nothing);

    // Nobody is in a room that there is not.
    alice.network.make_up(&SyncItem::RoomAccountData {
        room_id: RoomId::new("!nowhere"),
        event_type: PEER_RECORD.to_owned(),
        content: json!({ "v": 1 }),
    });
    world.sync(&alice);
    assert_eq!(world.kept(&alice, "found/").len(), 2);
    assert_eq!(world.goes_by(&alice, &carol.user), Registered::Nothing);
}

/// More than a sync brings at once.
#[test]
fn what_was_written_before_a_chat_shows_comes_from_the_server() {
    for is_blocked in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let mut alice = world.locked_phone(alice, &[&bob]);
        world.sync_all(&[&alice, &bob]);
        let texts: Vec<_> = (1..=15).map(|n| format!("message {n}")).collect();
        for text in &texts {
            world.send(&bob, &chat, text).unwrap();
        }
        world.sync(&alice);
        if is_blocked {
            world.block(&alice, &bob.user).unwrap();
        }
        world.give_record_key(&alice);
        // The user does not want to hear what a blocked account wrote.
        if is_blocked {
            world.restart(&mut alice);
            world.sync(&alice);
            assert_eq!(world.messages(&alice, &chat), []);
            world.unblock(&alice, &bob.user).unwrap();
        }
        let expected: Vec<_> = texts.iter().map(|text| ("bob", &text[..])).collect();
        assert_eq!(world.messages(&alice, &chat), said(&expected));
    }
}

/// The clock of a server can be ahead. The chat would stay above all others.
#[test]
fn nothing_in_a_found_chat_is_from_the_future() {
    let (mut world, alice, _bob, chat) = talking();
    let last = alice.view(&chat).unwrap().last_activity;
    world.pass(DAY);
    let alice = world.blank_phone(alice, &[]);
    let event = |at| {
        SyncItem::Timeline(RoomEvent {
            event_id: EventId::new("$ahead"),
            room_id: room_of(&chat),
            sender: UserId::new("@bob:hs1.usir.test"),
            origin_server_ts: at,
            event_type: MARKER.to_owned(),
            state_key: Some(String::new()),
            content: json!({ "v": 1 }),
            encryption: EventEncryption::Plain,
            replaces: None,
            sent_as: None,
        })
    };
    let now = world.clock.now();
    alice.network.make_up(&event(now.saturating_add(DAY)));
    world.sync(&alice);
    assert!(last < now);
    assert_eq!(alice.view(&chat).unwrap().last_activity, now);
}

/// The user goes back to a phone that they had before, with all that was on
/// it. For the server it is another device.
#[test]
fn a_phone_that_logs_in_again_finds_what_began_meanwhile() {
    let (mut world, alice, bob, chat) = talking();
    let carol = world.phone("carol");
    let other = world.second_device(&alice.client());
    let other = world.phone_on(other);
    world.sync(&other);
    let new = world.chat(&other, &carol);
    put_record(&world, &alice.user, &new, None);
    let again = world.second_device(&other.client());
    let alice = world.move_to(again, alice);
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), []);
    assert_eq!(alerts(&alice, &new), [ChatAlert::PeerUnconfirmed]);
    assert_eq!(world.registered(&alice, &chat), Some(world.master_key(&bob.user)));
}

/// The record that opens says whom the phone before went by. What no phone of
/// this account can have confirmed counts as little as no record, also when
/// it comes again.
#[test]
fn a_record_that_cannot_be_right_does_not_count() {
    let changes = [
        ("peer", "@alice:hs1.usir.test"),
        ("source", "membership"),
        ("peer_master_key", "key"),
    ];
    for ((field, value), is_own) in changes.into_iter().flat_map(|change| [(change, true), (change, false)]) {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = match is_own {
            true => world.chat(&alice, &bob),
            false => world.chat(&bob, &alice),
        };
        add_mallory(&mut world, &chat);
        let mut record = world.peer_record(&alice, &chat).unwrap();
        record[field] = value.into();
        let sealed = seal(&mut world, &alice, &chat, record);
        put_record(&world, &alice.user, &chat, Some(sealed.clone()));
        let alice = restored(&mut world, alice, &[&bob]);
        for _ in 0..2 {
            let expected = match is_own {
                true => vec![ChatAlert::PeerChoiceNeeded],
                false => vec![ChatAlert::ExtraAccount, ChatAlert::PeerUnconfirmed],
            };
            assert_eq!(alerts(&alice, &chat), expected, "{field}");
            put_record(&world, &alice.user, &chat, Some(sealed.clone()));
            world.sync(&alice);
        }
        match is_own {
            true => world.choose(&alice, &chat, &bob.user).unwrap(),
            false => world.confirm(&alice, &bob.user),
        }
        let record = world.peer_record(&alice, &chat).unwrap();
        assert_eq!(record["peer"], bob.user.as_str(), "{field}");
        assert_eq!(record["source"], "confirmed", "{field}");
    }
}

/// The server held the record back at first. It comes while the user is
/// about to choose somebody else.
/// The clock of the phone before was ahead of the one of this phone.
#[test]
fn what_the_user_confirms_counts_as_later_than_the_record() {
    let (mut world, alice, bob, chat) = talking();
    let ahead = world.clock.now().saturating_add(DAY).as_millis();
    let mut record = world.peer_record(&alice, &chat).unwrap();
    record["updated_ts"] = ahead.into();
    let sealed = seal(&mut world, &alice, &chat, record);
    put_record(&world, &alice.user, &chat, Some(sealed));
    let alice = restored(&mut world, alice, &[&bob]);
    world.reset_identity(&bob.client());
    world.check_elsewhere(&alice, &bob.user);
    world.confirm(&alice, &bob.user);
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer_master_key"], written(&world.master_key(&bob.user)));
    assert!(record["updated_ts"].as_i64().unwrap() > ahead);
}

/// The app was closed before it had checked the peer.
#[test]
fn the_peer_of_a_found_chat_is_checked_once_the_app_is_open_again() {
    let (mut world, alice, bob, chat) = talking();
    world.server.replace_identity(&bob.user).unwrap();
    let mut alice = world.blank_phone(alice, &[]);
    let _held = alice.network.hold(Call::CheckContact);
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), []);
    world.restart(&mut alice);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
}

#[test]
fn a_record_that_comes_late_says_who_the_peer_is() {
    let (mut world, alice, bob, chat) = talking();
    let mallory = add_mallory(&mut world, &chat);
    let record = world.server_record(&alice, &chat);
    put_record(&world, &alice.user, &chat, None);
    let alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerChoiceNeeded]);
    let check = alice.network.hold(Call::CheckContact);
    let (engine, id, peer) = (alice.engine(), chat.clone(), mallory.clone());
    let choice = world.begin(async move { engine.choose_peer(&id, &peer).await });
    put_record(&world, &alice.user, &chat, record);
    world.sync(&alice);
    check.open();
    world.run();
    let refused = choice.answer().unwrap().unwrap_err();
    assert_eq!(refused.code, codes::WRONG_STATE);
    assert_eq!(alice.view(&chat).unwrap().peer.as_ref(), Some(&bob.user));
    assert_eq!(world.registered(&alice, &chat), Some(world.master_key(&bob.user)));
    assert_eq!(others(&alice, &chat), BTreeSet::from([mallory]));
}

#[test]
fn what_a_newer_app_wrote_stays() {
    for in_the_record in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        let newer = if in_the_record {
            let mut record = world.peer_record(&alice, &chat).unwrap();
            record["v"] = 2.into();
            seal(&mut world, &alice, &chat, record)
        } else {
            let mut sealed = world.server_record(&alice, &chat).unwrap();
            sealed["v"] = 2.into();
            sealed["format"] = "usir-sealed-v2".into();
            sealed
        };
        put_record(&world, &alice.user, &chat, Some(newer.clone()));
        let alice = restored(&mut world, alice, &[&bob]);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);
        world.confirm(&alice, &bob.user);
        world.pass(DAY);
        assert_eq!(alerts(&alice, &chat), []);
        assert_eq!(world.server_record(&alice, &chat), Some(newer));

        // So the next phone asks as well.
        let alice = restored(&mut world, alice, &[&bob]);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);
    }
}

#[test]
fn after_a_reset_of_the_encryption_the_user_confirms_every_peer() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let chats = [(world.chat(&alice, &bob), &bob), (world.chat(&carol, &alice), &carol)];
    let before = chats.each_ref().map(|(chat, _)| world.server_record(&alice, chat));
    // The user has nothing any more that opens the secret storage.
    let mut alice = world.locked_phone(alice, &[]);
    world.sync(&alice);
    assert_eq!(alice.chats(), []);
    world.start_over(&alice);
    for (chat, peer) in &chats {
        assert_eq!(alerts(&alice, chat), [ChatAlert::PeerUnconfirmed]);
        assert_eq!(alice.view(chat).unwrap().peer.as_ref(), Some(&peer.user));
    }
    world.pass(DAY);
    world.restart(&mut alice);
    let now = chats.each_ref().map(|(chat, _)| world.server_record(&alice, chat));
    assert_eq!(now, before, "there is nothing to write yet");
    for (chat, peer) in &chats {
        world.confirm(&alice, &peer.user);
        assert_eq!(alerts(&alice, chat), []);
        let record = world.peer_record(&alice, chat).unwrap();
        assert_eq!(record["peer_master_key"], written(&world.master_key(&peer.user)));
    }
    let alice = restored(&mut world, alice, &[]);
    for (chat, _) in &chats {
        assert_eq!(alerts(&alice, chat), []);
    }
}

/// Without a record key there are no records.
#[test]
fn a_chat_from_before_the_first_record_key_gets_its_record_once_the_peer_is_confirmed() {
    let mut world = World::new();
    let alice = world.device("alice");
    let alice = world.phone_without_record_key(alice);
    let bob = world.phone("bob");
    let chat = world.chat(&alice, &bob);
    assert_eq!(world.server_record(&alice, &chat), None);
    let alice = world.locked_phone(alice, &[&bob]);
    world.sync(&alice);
    assert_eq!(alice.chats(), [], "there may be a record");
    world.set_up_record_key(&alice);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);
    assert_eq!(world.server_record(&alice, &chat), None);
    world.confirm(&alice, &bob.user);
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer_master_key"], written(&world.master_key(&bob.user)));
}

/// The phone before had none to give, or it got lost on the way. The chats show
/// all the same, and nobody has to confirm anything any more once it is there.
#[test]
fn chats_show_when_the_identity_came_without_the_record_key() {
    let mut world = World::new();
    let (first, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let chats = [(world.chat(&first, &bob), &bob), (world.chat(&carol, &first), &carol)];
    let before = chats.each_ref().map(|(chat, _)| world.server_record(&first, chat));
    let device = world.second_device(&first.client());
    world.log_out(&first.client());
    let mut alice = world.phone_without_record_key(device);
    world.sync(&alice);
    for _ in 0..2 {
        for (chat, peer) in &chats {
            assert_eq!(alerts(&alice, chat), [ChatAlert::PeerUnconfirmed]);
            assert_eq!(world.registered(&alice, chat), None);
            assert_eq!(world.goes_by(&alice, &peer.user), Registered::Lost);
        }
        world.pass(DAY);
        world.restart(&mut alice);
    }
    // The user confirms one of the two, and then brings the key after all.
    let [(chat, _), _] = &chats;
    world.confirm(&alice, &bob.user);
    assert_eq!(alerts(&alice, chat), []);
    world.pass(DAY);
    let now = chats.each_ref().map(|(chat, _)| world.server_record(&alice, chat));
    assert_eq!(now, before, "nothing can be written yet");
    world.give_record_key(&alice);
    for (chat, peer) in &chats {
        assert_eq!(alerts(&alice, chat), []);
        assert_eq!(world.registered(&alice, chat), Some(world.master_key(&peer.user)));
        assert!(world.peer_record(&alice, chat).is_some());
    }
}

/// The record says who the peer was, and the user has just said who it is.
#[test]
fn a_record_that_opens_later_gives_way_to_what_the_user_confirmed() {
    let mut world = World::new();
    let (first, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&first, &bob);
    let device = world.second_device(&first.client());
    world.log_out(&first.client());
    let alice = world.phone_without_record_key(device);
    world.reset_identity(&bob.client());
    world.sync(&alice);
    world.confirm(&alice, &bob.user);
    world.give_record_key(&alice);
    assert_eq!(alerts(&alice, &chat), []);
    let key = world.master_key(&bob.user);
    assert_eq!(world.registered(&alice, &chat), Some(key.clone()));
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer_master_key"], written(&key));
}

/// The phone before is still in use, and the new one has had its first sync.
/// From then on the server alone cannot say that a room is a chat of hers.
#[test]
fn a_chat_of_the_phone_before_shows_once_the_record_key_is_there() {
    let mut world = World::new();
    let (first, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let with_bob = world.chat(&first, &bob);
    let device = world.second_device(&first.client());
    let mut alice = world.phone_without_record_key(device);
    world.sync(&alice);
    let with_carol = world.chat(&first, &carol);
    world.sync(&alice);
    world.pass(DAY);
    world.restart(&mut alice);
    world.pass(DAY);
    assert_eq!(alice.state(&with_bob), Some(ChatState::Active));
    assert_eq!(alice.state(&with_carol), None);
    world.log_out(&first.client());
    world.give_record_key(&alice);
    for (chat, peer) in [(&with_bob, &bob), (&with_carol, &carol)] {
        assert_eq!(alerts(&alice, chat), []);
        assert_eq!(world.registered(&alice, chat), Some(world.master_key(&peer.user)));
    }
}

/// Alice's phone found the chat without its record, and she moves on before
/// she has confirmed who the peer is.
#[test]
fn a_chat_from_a_backup_gets_its_record_once_the_peer_is_confirmed() {
    for syncs_first in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        put_record(&world, &alice.user, &chat, None);
        let alice = world.blank_phone(alice, &[&bob]);
        world.sync(&alice);
        let rows = world.backup(&alice);
        let mut alice = world.blank_phone(alice, &[&bob]);
        if syncs_first {
            world.sync(&alice);
        }
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync(&alice);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);
        // The page where she does that checks it.
        world.check_elsewhere(&alice, &bob.user);
        world.confirm(&alice, &bob.user);
        assert_eq!(alerts(&alice, &chat), []);
        let record = world.peer_record(&alice, &chat).expect("a peer record");
        assert_eq!(record["peer_master_key"], written(&world.master_key(&bob.user)));
    }
}

/// The account has nowhere to keep a record key, so nobody has to wait for
/// one.
#[test]
fn without_recovery_the_chats_show_at_once_and_get_their_records_later() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let server = world.server.clone();
    let first = world.call(async move {
        let first = server.logged_in_client("alice").await;
        first.bootstrap_cross_signing().await.unwrap();
        Arc::new(first)
    });
    let alice = world.phone_without_record_key(first);
    let chat = world.chat(&alice, &bob);
    world.log_out(&alice.client());
    let server = world.server.clone();
    let new = world.call(async move { Arc::new(server.logged_in_client("alice").await) });
    world.reset_identity(&new);
    let alice = world.phone_without_record_key(new);
    // Of a record key that the account had once.
    let sealed = world.server_record(&bob, &chat);
    put_record(&world, &alice.user, &chat, sealed.clone());
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::PeerUnconfirmed]);
    world.confirm(&alice, &bob.user);
    world.pass(DAY);
    assert_eq!(alerts(&alice, &chat), []);
    assert_eq!(world.server_record(&alice, &chat), sealed);
    world.start_over(&alice);
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer_master_key"], written(&world.master_key(&bob.user)));
}

#[test]
fn what_a_sync_brought_counts_also_when_the_phone_could_not_keep_it() {
    let (mut world, alice, bob, chat) = talking();
    let mut alice = world.blank_phone(alice, &[&bob]);
    alice.disk.set_full(true);
    world.sync(&alice);
    assert_eq!(alice.chats(), []);
    world.restart(&mut alice);
    assert_eq!(alice.chats(), []);
    alice.disk.set_full(false);
    world.restart(&mut alice);
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), []);
    assert_eq!(world.registered(&alice, &chat), Some(world.master_key(&bob.user)));
}

/// The server alone says that this account joined.
#[test]
fn a_phone_in_use_takes_in_no_room_without_a_record() {
    let (mut world, mut alice, bob, chat) = talking();
    let mallory = world.device("mallory");
    let room = world.invite(&mallory, &alice.user);
    world.server.force_join(&room, &alice.user).unwrap();
    let another = ConversationId::new(format!("dm/{room}"));
    // Neither what is no record nor the one of another chat makes it one.
    for record in [Some(json!({ "v": 1 })), world.server_record(&alice, &chat), None] {
        put_record(&world, &alice.user, &another, record);
        world.sync(&alice);
        world.restart(&mut alice);
        world.pass(DAY);
        assert_eq!(alice.view(&another), None);
        assert_eq!(world.kept(&alice, "found/"), Vec::<String>::new());
    }
    assert_eq!(alice.chats().len(), 1);
    world.send(&bob, &chat, "Hello").unwrap();
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
}

/// The user goes on with the old phone until the move is over.
#[test]
fn a_chat_that_the_old_phone_took_in_during_the_move_comes_with_its_record() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let new = world.second_device(&alice.client());
    let new = world.phone_on(new);
    world.sync(&new);
    let chats = [(world.chat(&alice, &bob), &bob), (world.chat(&carol, &alice), &carol)];
    world.sync(&new);
    for (chat, peer) in &chats {
        let view = new.view(chat).unwrap();
        assert_eq!((view.peer.as_ref(), view.state), (Some(&peer.user), ChatState::Active));
        assert_eq!(view.alerts, []);
        assert_eq!(world.registered(&new, chat), Some(world.master_key(&peer.user)));
    }
}

/// This phone knows neither the note of the request nor the community that
/// it named.
#[test]
fn a_request_of_the_phone_before_does_not_go_again() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start_with(&bob.user, "It is Alice")).unwrap();
    world.sync(&bob);
    let mut alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    alice.network.take_to_devices();
    for _ in 0..3 {
        world.sync_all(&[&bob, &alice]);
        world.pass(DAY);
        world.restart(&mut alice);
        let requests = alice.network.take_to_devices().into_iter();
        assert_eq!(requests.filter(|(kind, _)| kind == REQUEST).count(), 0);
    }
    assert_eq!(note_of(&bob.view(&chat).unwrap()), Some("It is Alice"));
    world.accept(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

/// Rooms of another kind that have the marker of a direct chat or a record,
/// and one that the server shows with another creator than its ID proves.
#[test]
fn what_only_looks_like_a_chat_stays_out() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let mallory = world.device("mallory");
    for (field, content) in [("type", json!("m.space")), ("org.usir.origin", json!({}))] {
        let mut room = chat_room(&alice.user);
        room.creation_content.insert(field.to_owned(), content);
        let mallory = mallory.clone();
        let room = world.call(async move { mallory.create_room(room).await.unwrap() });
        world.server.force_join(&room, &alice.user).unwrap();
    }
    let made_up = world.invite(&mallory, &alice.user);
    world.server.force_join(&made_up, &alice.user).unwrap();
    world
        .server
        .show_creation(&made_up, &bob.user, json!({ "room_version": "12" }))
        .unwrap();
    // One that another module of the app takes for its own.
    let taken = world.invite(&mallory, &alice.user);
    world.server.force_join(&taken, &alice.user).unwrap();
    // One without the marker.
    let mut room = chat_room(&alice.user);
    room.initial_state.clear();
    let unmarked = world.call(async move { mallory.create_room(room).await.unwrap() });
    world.server.force_join(&unmarked, &alice.user).unwrap();

    let mut alice = world.locked_phone(alice, &[]);
    let has_record = ConversationId::new(format!("dm/{unmarked}"));
    put_record(&world, &alice.user, &has_record, Some(json!({ "v": 1 })));
    world.sync(&alice);
    assert_eq!(world.kept(&alice, "found/").len(), 5);
    let client = alice.client();
    let rule = KeyRule::Community {
        space: RoomId::new("!space:hs1.usir.test"),
    };
    world.call(async move { client.set_key_rule(&taken, rule).await.unwrap() });
    world.give_record_key(&alice);
    for _ in 0..2 {
        assert_eq!(alice.chats(), []);
        assert_eq!(world.kept(&alice, "found/"), Vec::<String>::new());
        world.restart(&mut alice);
    }
}

#[test]
fn a_deleted_chat_leaves_the_question_who_the_peer_is() {
    let (mut world, alice, bob, chat) = talking();
    put_record(&world, &alice.user, &chat, None);
    let mut alice = restored(&mut world, alice, &[&bob]);
    world.delete(&alice, &chat).unwrap();
    assert_eq!(alice.chats(), []);
    for _ in 0..2 {
        assert_eq!(world.goes_by(&alice, &bob.user), Registered::Lost);
        let error = world.start(&alice, start(&bob.user)).unwrap_err();
        assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
        world.restart(&mut alice);
    }
    world.confirm(&alice, &bob.user);
    let new = world.start(&alice, start(&bob.user)).unwrap();
    assert_ne!(new, chat);
    assert_eq!(alerts(&alice, &new), []);
}

#[test]
fn a_request_of_a_peer_that_nobody_confirmed_waits_for_that_too() {
    let (mut world, alice, bob, chat) = talking();
    put_record(&world, &alice.user, &chat, None);
    let alice = restored(&mut world, alice, &[&bob]);
    // Bob has deleted the chat, and asks for a new one.
    world.delete(&bob, &chat).unwrap();
    let asked = world.request(&bob, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    let error = world.accept(&alice, &asked).unwrap_err();
    assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
    world.confirm(&alice, &bob.user);
    world.accept(&alice, &asked).unwrap();
    for chat in [&chat, &asked] {
        assert_eq!(alerts(&alice, chat), []);
    }
}

/// Another chat knows the identity of the account, and not that this is the
/// account that the user had this chat with.
#[test]
fn a_chat_without_its_record_asks_although_another_one_knows_the_account() {
    for swapped in [false, true] {
        let (mut world, alice, bob, known) = talking();
        world.delete(&bob, &known).unwrap();
        world.sync(&alice);
        let lost = world.chat(&bob, &alice);
        let genuine = world.master_key(&bob.user);
        put_record(&world, &alice.user, &lost, None);
        if swapped {
            world.server.replace_identity(&bob.user).unwrap();
        }
        let alice = restored(&mut world, alice, &[]);
        assert_eq!(alice.state(&known), Some(ChatState::PeerLeft));
        assert_eq!(alice.state(&lost), Some(ChatState::Active));
        assert_eq!(world.registered(&alice, &known), Some(genuine));
        let expected = if swapped {
            vec![ChatAlert::IdentityChanged]
        } else {
            vec![]
        };
        assert_eq!(alerts(&alice, &known), expected);
        assert_eq!(alerts(&alice, &lost), [ChatAlert::PeerUnconfirmed]);
        assert_eq!(world.goes_by(&alice, &bob.user), Registered::Lost);

        world.confirm(&alice, &bob.user);
        let shown = world.master_key(&bob.user);
        assert_eq!(world.goes_by(&alice, &bob.user), Registered::Key(shown.clone()));
        for chat in [&known, &lost] {
            assert_eq!(alerts(&alice, chat), []);
            assert_eq!(world.registered(&alice, chat), Some(shown.clone()));
            let record = world.peer_record(&alice, chat).unwrap();
            assert_eq!(record["peer_master_key"], written(&shown));
        }
    }
}

/// The provider says it once, when nobody may be listening: the next start
/// finds out.
#[test]
fn records_follow_a_record_key_that_changed_while_the_app_was_closed() {
    let mut world = World::new();
    let (mut alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let chats = [(world.chat(&alice, &bob), &bob), (world.chat(&carol, &alice), &carol)];
    let before = chats
        .each_ref()
        .map(|(chat, _)| world.server_record(&alice, chat).unwrap());
    world.close(&mut alice);
    world.start_over(&alice);
    world.pass(MINUTE);
    world.open(&mut alice);
    let after = chats
        .each_ref()
        .map(|(chat, _)| world.server_record(&alice, chat).unwrap());
    for (before, after) in before.iter().zip(&after) {
        assert_ne!(before["kid"], after["kid"]);
    }
    for (chat, peer) in &chats {
        let record = world.peer_record(&alice, chat).unwrap();
        assert_eq!(record["peer_master_key"], written(&world.master_key(&peer.user)));
    }
    // Once is enough.
    world.pass(DAY);
    alice.network.take_calls();
    world.restart(&mut alice);
    assert!(!alice.network.take_calls().contains(&Call::WriteRecord));
}

/// The server shows records that another key sealed, or a newer app.
#[test]
fn a_phone_in_use_leaves_a_record_that_it_cannot_open() {
    for is_newer in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        let there = if is_newer {
            let mut sealed = world.server_record(&alice, &chat).unwrap();
            sealed["v"] = 2.into();
            sealed
        } else {
            // One of an earlier key of the account, as far as anyone can say.
            world.server_record(&bob, &chat).unwrap()
        };
        put_record(&world, &alice.user, &chat, Some(there.clone()));
        world.reset_identity(&bob.client());
        world.sync(&alice);
        world.pass(DAY);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
        world.confirm(&alice, &bob.user);
        world.pass(DAY);
        assert_eq!(world.registered(&alice, &chat), Some(world.master_key(&bob.user)));
        assert_eq!(world.server_record(&alice, &chat), Some(there));
    }
}

#[test]
fn both_can_have_new_phones_at_once() {
    let (mut world, alice, bob, chat) = talking();
    let alice = world.blank_phone(alice, &[]);
    let bob = world.blank_phone(bob, &[&alice]);
    world.sync_all(&[&alice, &bob]);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    world.send(&bob, &chat, "Hello Alice").unwrap();
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(alerts(phone, &chat), []);
        assert_eq!(world.progress(phone, &chat), []);
        let talk = said(&[("alice", "Hello"), ("bob", "Hello Alice")]);
        assert_eq!(world.messages(phone, &chat), talk);
    }
}

/// The server does not know them, so the user sets them again.
#[test]
fn the_delivery_settings_start_over_and_the_peer_hears_of_it() {
    let (mut world, alice, bob, chat) = talking();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.sync(&bob);
    let peers = |phone: &Phone| phone.view(&chat).unwrap().settings.peer_never_server;
    assert_eq!(peers(&bob), Some(true));
    world.pass(SECOND);
    let alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(alice.view(&chat).unwrap().settings.never_server, None);
    world.sync(&bob);
    assert_eq!(peers(&bob), Some(false));
    // The peer's own ones come again as soon as it hears of the new phone.
    world.set_never_server(&bob, &chat, Some(true)).unwrap();
    world.sync(&alice);
    assert_eq!(peers(&alice), Some(true));
}

/// Another device of the account leaves a chat while this phone waits for
/// the record key.
#[test]
fn a_chat_that_is_left_before_the_record_key_comes_does_not_show() {
    for closed in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let mut alice = world.locked_phone(alice, &[&bob]);
        world.sync(&alice);
        let (client, room) = (alice.client(), room_of(&chat));
        world.call(async move { client.leave(&room).await.unwrap() });
        world.sync(&alice);
        if closed {
            world.close(&mut alice);
        }
        world.give_record_key(&alice);
        if closed {
            world.open(&mut alice);
        }
        assert_eq!(alice.chats(), []);
        assert_eq!(world.kept(&alice, "found/"), Vec::<String>::new());
        // Nothing keeps the two from starting anew.
        let new = world.start(&alice, start(&bob.user)).unwrap();
        world.sync(&bob);
        assert_eq!(bob.state(&new), Some(ChatState::Incoming));
    }
}

/// The user does not wait for the first sync.
#[test]
fn a_chat_that_starts_during_the_first_sync_is_no_found_one() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let alice = world.blank_phone(alice, &[]);
    let answer = alice.network.hold_answer(Call::CreateRoom);
    let starting = alice.starting(start_with(&bob.user, "Hello"));
    let starting = world.begin(starting);
    world.sync(&alice);
    world.pass(MINUTE);
    assert_eq!(alice.chats(), []);
    answer.open();
    world.run();
    let chat = starting.answer().unwrap().unwrap();
    world.pass(MINUTE);
    let view = alice.view(&chat).unwrap();
    assert_eq!((view.state, view.alerts), (ChatState::Requested, vec![]));
    assert_eq!(world.found(&alice), BTreeSet::new());
    assert_eq!(world.kept(&alice, "found/"), Vec::<String>::new());
    world.sync(&bob);
    assert_eq!(note_of(&bob.view(&chat).unwrap()), Some("Hello"));
}

// --- With a backup after all ----------------------------------------------

/// The user confirmed another identity of Bob after the backup was written,
/// perhaps while the app was asking for that, and the record says so.
#[test]
fn an_old_backup_learns_from_the_record_what_the_user_confirmed_since() {
    for (syncs_first, asked) in [(false, false), (true, false), (false, true)] {
        let (mut world, alice, bob, chat) = talking();
        let mut rows = world.backup(&alice);
        world.pass(DAY);
        world.reset_identity(&bob.client());
        world.sync(&alice);
        world.check_peer(&alice, &chat).unwrap();
        if asked {
            rows = world.backup(&alice);
        }
        world.confirm(&alice, &bob.user);
        let confirmed = world.master_key(&bob.user);
        let mut alice = world.blank_phone(alice, &[&bob]);
        if syncs_first {
            world.sync(&alice);
        }
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync(&alice);
        assert_eq!(alerts(&alice, &chat), []);
        assert_eq!(world.registered(&alice, &chat), Some(confirmed));
    }
}

/// Only one of two chats with Bob still has its record.
#[test]
fn what_one_record_says_counts_for_every_chat_with_the_peer() {
    let (mut world, alice, bob, over) = talking();
    world.delete(&bob, &over).unwrap();
    world.sync(&alice);
    let chat = world.chat(&bob, &alice);
    let rows = world.backup(&alice);
    world.pass(DAY);
    world.reset_identity(&bob.client());
    world.sync(&alice);
    world.check_peer(&alice, &chat).unwrap();
    world.confirm(&alice, &bob.user);
    let confirmed = world.master_key(&bob.user);
    put_record(&world, &alice.user, &over, None);
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    for chat in [&chat, &over] {
        assert_eq!(alerts(&alice, chat), []);
        assert_eq!(world.registered(&alice, chat), Some(confirmed.clone()));
        let record = world.peer_record(&alice, chat).unwrap();
        assert_eq!(record["peer_master_key"], written(&confirmed));
    }
}

/// The app was asking for Bob's new identity when the backup was written, and
/// the user confirmed it since. On the new phone the app is closed as soon as
/// it has read that, before it could compare what Bob's account shows now.
#[test]
fn what_the_user_confirmed_since_the_backup_is_asked_no_more_although_the_app_was_closed() {
    let (mut world, alice, bob, over) = talking();
    world.delete(&bob, &over).unwrap();
    world.sync(&alice);
    let chat = world.chat(&bob, &alice);
    world.reset_identity(&bob.client());
    world.sync(&alice);
    world.check_peer(&alice, &chat).unwrap();
    let rows = world.backup(&alice);
    world.confirm(&alice, &bob.user);
    let confirmed = world.master_key(&bob.user);
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    let _held = alice.network.hold(Call::CheckContact);
    world.sync(&alice);
    for chat in [&chat, &over] {
        assert_eq!(alerts(&alice, chat), [ChatAlert::IdentityChanged]);
        assert_eq!(world.registered(&alice, chat), Some(confirmed.clone()));
    }
    world.restart(&mut alice);
    for chat in [&chat, &over] {
        assert_eq!(alerts(&alice, chat), []);
    }
    world.send(&alice, &chat, "Here I am").unwrap();
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Here I am")]));
}

/// The record of one chat with Bob names the identity from before, and the
/// one of the other chat comes later.
#[test]
fn a_record_that_comes_late_counts_for_the_other_chats_too() {
    let (mut world, alice, bob, over) = talking();
    world.delete(&bob, &over).unwrap();
    world.sync(&alice);
    let chat = world.chat(&bob, &alice);
    let (first, before) = (world.server_record(&alice, &over), world.master_key(&bob.user));
    world.pass(DAY);
    world.reset_identity(&bob.client());
    world.sync(&alice);
    world.check_peer(&alice, &chat).unwrap();
    world.confirm(&alice, &bob.user);
    let (last, confirmed) = (world.server_record(&alice, &chat), world.master_key(&bob.user));
    put_record(&world, &alice.user, &over, first);
    put_record(&world, &alice.user, &chat, None);
    let alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(world.registered(&alice, &over), Some(before));
    assert_eq!(world.registered(&alice, &chat), None);

    put_record(&world, &alice.user, &chat, last);
    world.sync(&alice);
    for chat in [&chat, &over] {
        assert_eq!(world.registered(&alice, chat), Some(confirmed.clone()));
        let record = world.peer_record(&alice, chat).unwrap();
        assert_eq!(record["peer_master_key"], written(&confirmed));
    }
}

/// The backup knows who the peer is. No record makes it somebody else.
#[test]
fn a_record_that_names_somebody_else_than_the_backup_does_not_count() {
    let (mut world, alice, bob, chat) = talking();
    let rows = world.backup(&alice);
    let mallory = add_mallory(&mut world, &chat);
    let genuine = world.master_key(&bob.user);
    let mut record = world.peer_record(&alice, &chat).unwrap();
    record["peer"] = mallory.as_str().into();
    record["peer_master_key"] = written(&world.master_key(&mallory)).into();
    record["identity_confirmed"] = true.into();
    let sealed = seal(&mut world, &alice, &chat, record);
    put_record(&world, &alice.user, &chat, Some(sealed));
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::ExtraAccount]);
    assert_eq!(world.registered(&alice, &chat), Some(genuine.clone()));
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer"], bob.user.as_str());
    assert_eq!(record["peer_master_key"], written(&genuine));
}

/// Of two identities that the user never confirmed the one that a phone saw
/// first counts.
#[test]
fn a_later_record_does_not_count_unless_the_user_confirmed_it() {
    let (mut world, alice, bob, chat) = talking();
    let rows = world.backup(&alice);
    let genuine = world.master_key(&bob.user);
    world.pass(MINUTE);
    let mallory = world.phone("mallory").user;
    let mut record = world.peer_record(&alice, &chat).unwrap();
    record["peer_master_key"] = written(&world.master_key(&mallory)).into();
    record["updated_ts"] = world.clock.now().as_millis().into();
    let sealed = seal(&mut world, &alice, &chat, record);
    put_record(&world, &alice.user, &chat, Some(sealed));
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), []);
    assert_eq!(world.registered(&alice, &chat), Some(genuine));
}

/// The phone asks once what the server has before it writes anything.
#[test]
fn a_record_that_says_what_the_backup_does_stays_as_it_is() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // The backup says that the phone still had to write it.
    let gate = alice.network.hold_answer(Call::WriteRecord);
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    let rows = world.backup(&alice);
    gate.open();
    world.run();
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    let calls = alice.network.take_calls();
    let count = |which| calls.iter().filter(|call| **call == which).count();
    assert_eq!((count(Call::ReadRecord), count(Call::WriteRecord)), (1, 0));
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
}

/// The phone was still waiting for the record key when the backup came.
#[test]
fn a_chat_that_the_backup_brings_is_looked_for_no_more() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    let rows = world.backup(&alice);
    let mut alice = world.locked_phone(alice, &[&bob]);
    world.sync(&alice);
    assert_eq!(world.kept(&alice, "found/").len(), 1);
    world.import(&mut alice, &rows, ImportSource::File);
    assert_eq!(world.kept(&alice, "found/"), Vec::<String>::new());
    world.give_record_key(&alice);
    assert_eq!(world.found(&alice), BTreeSet::new());
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Hello")]));
}

/// The user deleted a chat on the phone before, which could not leave the
/// room any more.
#[test]
fn a_chat_that_was_deleted_goes_unless_the_user_went_on_with_it() {
    for goes_on in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        world.back_up_keys(&alice);
        world.send(&bob, &chat, "Hello Alice").unwrap();
        world.sync_all(&[&alice, &bob]);
        world.set_online(&alice, false);
        world.delete(&alice, &chat).unwrap();
        let rows = world.backup(&alice);
        let mut alice = restored(&mut world, alice, &[&bob]);
        // What the server still has of it is from before.
        world.restore_keys(&alice);
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello Alice")]));
        assert_eq!(alice.state(&chat), Some(ChatState::Active));
        if goes_on {
            world.send(&alice, &chat, "Hello").unwrap();
        }
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(alice.state(&chat).is_some(), goes_on);
        let shown = if goes_on {
            ChatState::Active
        } else {
            ChatState::PeerLeft
        };
        assert_eq!(bob.state(&chat), Some(shown));
    }
}

/// The phone before showed a later request of the same account in place of
/// this one. The user accepted this one on another phone since.
#[test]
fn a_request_that_was_set_aside_does_not_end_the_chat() {
    let mut world = World::new();
    let (alice, bob) = (world.device("alice"), world.phone("bob"));
    let (room, _) = ask_twice(&mut world, &alice, &bob);
    let rows = world.backup(&bob);
    let (client, joined) = (bob.client(), room.clone());
    world.call(async move { client.join(&joined).await.unwrap() });
    let mut bob = restored(&mut world, bob, &[]);
    let chat = ConversationId::of_direct_chat(&room);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    world.import(&mut bob, &rows, ImportSource::File);
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
}

/// The server shows an earlier record than the last one.
#[test]
fn a_record_from_before_the_backup_gives_way_to_it() {
    for syncs_first in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let earlier = world.server_record(&alice, &chat);
        world.pass(DAY);
        world.reset_identity(&bob.client());
        world.sync(&alice);
        world.check_peer(&alice, &chat).unwrap();
        world.confirm(&alice, &bob.user);
        let confirmed = world.master_key(&bob.user);
        let rows = world.backup(&alice);
        put_record(&world, &alice.user, &chat, earlier);
        let mut alice = world.blank_phone(alice, &[&bob]);
        if syncs_first {
            world.sync(&alice);
            assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
        }
        world.import(&mut alice, &rows, ImportSource::File);
        world.sync(&alice);
        assert_eq!(alerts(&alice, &chat), []);
        assert_eq!(world.registered(&alice, &chat), Some(confirmed.clone()));
        let record = world.peer_record(&alice, &chat).unwrap();
        assert_eq!(record["peer_master_key"], written(&confirmed));
    }
}

/// The backup says who the peer is where the record does not.
#[test]
fn a_backup_answers_who_the_peer_is() {
    for has_mallory in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let rows = world.backup(&alice);
        let mallory = has_mallory.then(|| add_mallory(&mut world, &chat));
        put_record(&world, &alice.user, &chat, None);
        let mut alice = restored(&mut world, alice, &[&bob]);
        let asks = if has_mallory {
            ChatAlert::PeerChoiceNeeded
        } else {
            ChatAlert::PeerUnconfirmed
        };
        assert_eq!(alerts(&alice, &chat), [asks]);
        world.import(&mut alice, &rows, ImportSource::File);
        let view = alice.view(&chat).unwrap();
        assert_eq!(view.peer.as_ref(), Some(&bob.user));
        let extra = if has_mallory {
            vec![ChatAlert::ExtraAccount]
        } else {
            vec![]
        };
        assert_eq!(view.alerts, extra);
        assert_eq!(others(&alice, &chat), mallory.into_iter().collect());
        let record = world.peer_record(&alice, &chat).unwrap();
        assert_eq!(record["peer_master_key"], written(&world.master_key(&bob.user)));
        world.send(&alice, &chat, "Here I am").unwrap();
        world.sync(&bob);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Here I am")]));
    }
}

/// Bob's phone could not check the old phone any more, so he has not seen the
/// request yet.
#[test]
fn a_request_is_whole_again_once_the_backup_is_there() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start_with(&bob.user, "It is Alice")).unwrap();
    let rows = world.backup(&alice);
    let mut alice = restored(&mut world, alice, &[]);
    world.sync_all(&[&bob, &alice]);
    assert_eq!(bob.state(&chat), None);
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    assert_eq!(note_of(&alice.view(&chat).unwrap()), None);

    world.import(&mut alice, &rows, ImportSource::File);
    assert_eq!(note_of(&alice.view(&chat).unwrap()), Some("It is Alice"));
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    assert_eq!(note_of(&bob.view(&chat).unwrap()), Some("It is Alice"));
    world.accept(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "It is Alice")]));
}

/// What the server cannot know: how the user wants the messages of a chat to
/// go, and what was in it.
#[test]
fn what_the_user_set_and_wrote_comes_back_with_the_backup() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.set_hide_ip(&alice, &chat, Some(true)).unwrap();
    let settings = alice.view(&chat).unwrap().settings;
    let rows = world.backup(&alice);
    world.pass(SECOND);
    let mut alice = restored(&mut world, alice, &[&bob]);
    assert_eq!(world.messages(&alice, &chat), []);
    world.import(&mut alice, &rows, ImportSource::File);
    let now = alice.view(&chat).unwrap().settings;
    assert_eq!(
        (now.never_server, now.hide_ip),
        (settings.never_server, settings.hide_ip)
    );
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Hello")]));
    world.sync(&bob);
    assert_eq!(bob.view(&chat).unwrap().settings.peer_never_server, Some(true));
}

/// A backup of `phone` from before the account replaced its key. All that it
/// says of a chat is that there was one, and what was in it.
fn backup_of_an_earlier_key(world: &mut World, phone: &Phone) -> Vec<ArchiveRow> {
    let mut rows = world.backup(phone);
    rows.retain(|row| matches!(row, ArchiveRow::Conversation(_) | ArchiveRow::Message(_)));
    for row in &mut rows {
        match row {
            ArchiveRow::Conversation(chat) => {
                chat.data = json!({});
                // The two talked on without the server.
                chat.last_activity = world.clock.now();
            }
            ArchiveRow::Message(message) => assert!(message.mark_from_old_backup()),
            _ => unreachable!(),
        }
    }
    rows
}

#[test]
fn a_chat_in_a_backup_of_an_earlier_key_goes_on_by_its_record() {
    for has_record in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        world.send(&bob, &chat, "Hello").unwrap();
        world.sync_all(&[&alice, &bob]);
        world.pass(DAY);
        let last = world.clock.now();
        let rows = backup_of_an_earlier_key(&mut world, &alice);
        if !has_record {
            put_record(&world, &alice.user, &chat, None);
        }
        world.pass(DAY);
        let mut alice = world.blank_phone(alice, &[&bob]);
        world.import(&mut alice, &rows, ImportSource::File);
        assert_eq!(alice.chats(), []);
        world.sync(&alice);
        assert_eq!(alice.view(&chat).unwrap().last_activity, last);
        let asks = if has_record {
            vec![]
        } else {
            vec![ChatAlert::PeerUnconfirmed]
        };
        assert_eq!(alerts(&alice, &chat), asks);
        let old = said(&[("bob", "Hello")]);
        assert_eq!(
            world.messages(&alice, &chat),
            old,
            "nobody vouches for it, and it is there"
        );
    }
}

/// The account has left the room since the backup.
#[test]
fn a_chat_in_a_backup_of_an_earlier_key_stays_out_when_it_is_over() {
    let (mut world, alice, bob, chat) = talking();
    let rows = backup_of_an_earlier_key(&mut world, &alice);
    world.delete(&alice, &chat).unwrap();
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    alice.network.take_calls();
    world.sync(&alice);
    world.pass(DAY);
    assert_eq!(alice.chats(), []);
    assert_eq!(alice.network.take_calls(), [Call::CompleteMembers]);
    assert_eq!(world.kept(&alice, "found/"), Vec::<String>::new());
}

// --- Key identities --------------------------------------------------------

/// The server shows what the peer declared before it replaced its key, and
/// the identity it had then. That key may be in other hands. A backup from
/// that time makes no difference.
#[test]
fn a_key_identity_has_to_show_the_key_that_the_record_names() {
    for (has_record, has_backup) in [(true, false), (false, false), (true, true)] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
        let chat = world.chat(&alice, &bob);
        let rows = world.backup(&alice);
        let (declaration, identity) = (world.identities.declaration(&bob.user), world.master_key(&bob.user));
        world.pass(DAY);
        rotate(&mut world, &bob);
        world.check_peer(&alice, &chat).unwrap();
        world.confirm(&alice, &bob.user);
        if !has_record {
            put_record(&world, &alice.user, &chat, None);
        }
        let genuine = world.identities.declaration(&bob.user);
        let confirmed = world.master_key(&bob.user);
        world.identities.set_declaration(&bob.user, declaration);
        world.server.show_identity(&bob.user, &identity).unwrap();
        let mut alice = world.blank_phone(alice, &[]);
        if has_backup {
            world.import(&mut alice, &rows, ImportSource::File);
        }
        world.sync(&alice);
        let refuses = if has_record {
            ChatAlert::IdentityRefused
        } else {
            ChatAlert::PeerUnconfirmed
        };
        assert_eq!(alerts(&alice, &chat), [refuses]);

        world.identities.set_declaration(&bob.user, genuine);
        world.server.show_identity(&bob.user, &confirmed).unwrap();
        world.pass(DAY);
        world.check_peer(&alice, &chat).unwrap();
        let fine = if has_record {
            vec![]
        } else {
            vec![ChatAlert::PeerUnconfirmed]
        };
        assert_eq!(alerts(&alice, &chat), fine);
    }
}
