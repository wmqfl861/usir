// SPDX-License-Identifier: AGPL-3.0-only

//! The registered peer: who may be in a chat, and what a change of its
//! identity does.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use usir_dm::codes;
use usir_dm::engine::{ChatAlert, ChatState, OtherAccount, Registered};
use usir_testkit::identity::FakeDeclaration;
use usir_types::archive::ImportSource;
use usir_types::identity::{IdentityProvider, MnemonicLanguage};
use usir_types::matrix::{KeyRule, MatrixGateway};
use usir_types::{Clock, ConversationId, ErrorKind, MasterKey, UserId, UsirError};

use crate::network::{Call, Fault, Network};
use crate::world::{Phone, World, room_of, start, start_with, written};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How often the engine asked the server about an identity since the last
/// time.
fn checks(phone: &Phone) -> usize {
    let calls = phone.network.take_calls();
    calls.into_iter().filter(|call| *call == Call::CheckContact).count()
}

fn has_checked(phone: &Phone) -> bool {
    checks(phone) > 0
}

/// Whom the room keys of the chat go to.
fn registered(phone: &Phone, chat: &ConversationId) -> MasterKey {
    match phone.client().key_rule(&room_of(chat)) {
        Some(KeyRule::Direct { master_key, .. }) => master_key,
        other => panic!("no direct key rule: {other:?}"),
    }
}

#[test]
fn an_account_that_the_server_adds_shows_as_an_alert() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let mallory = world.device("mallory");
    let chat = world.chat(&alice, &bob);
    let room = room_of(&chat);
    let added = mallory.session().unwrap().user_id;
    // It may well call itself like one of the two.
    world.server.set_global_name(&added, Some("Bob")).unwrap();
    world.server.force_join(&room, &added).unwrap();
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        let view = phone.view(&chat).unwrap();
        assert_eq!(view.alerts, [ChatAlert::ExtraAccount]);
        let other = OtherAccount {
            user_id: added.clone(),
            name: Some("Bob".to_owned()),
        };
        assert_eq!(view.others, [other]);
        assert_eq!(view.state, ChatState::Active, "the two go on");
        let peer = if phone.user == alice.user { &bob } else { &alice };
        assert_eq!(view.peer.as_ref(), Some(&peer.user));
    }
    let others = |phone: &Phone| {
        let others = phone.view(&chat).unwrap().others;
        others.into_iter().map(|other| other.user_id).collect::<Vec<_>>()
    };
    let trudy = world.device("trudy");
    let next = trudy.session().unwrap().user_id;
    world.server.force_join(&room, &next).unwrap();
    world.sync(&alice);
    assert_eq!(others(&alice), [added, next.clone()]);
    for (other, stay) in [(mallory, vec![next]), (trudy, Vec::new())] {
        let room = room.clone();
        world.call(async move { other.leave(&room).await.unwrap() });
        world.sync(&alice);
        // The gateway keeps the events of the third account to itself.
        world.check_peer(&alice, &chat).unwrap();
        assert_eq!(others(&alice), stay);
    }
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
}

/// Before a message goes through the server the phone asks for the whole list
/// of the members, and that says more than the syncs did.
#[test]
fn the_whole_list_of_the_members_tells_what_no_sync_did() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&bob, &alice);
    world.server.hide_member(&room_of(&chat), &bob.user).unwrap();
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(alice.view(&chat).unwrap().state, ChatState::Active);

    world.send(&alice, &chat, "Are you there?").unwrap();
    world.sync(&alice);
    assert_eq!(alice.view(&chat).unwrap().state, ChatState::PeerLeft);
}

#[test]
fn a_swapped_identity_stops_the_chat_until_the_user_confirms_it() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    let genuine = world.master_key(&bob.user);
    world.server.replace_identity(&bob.user).unwrap();
    let swapped = world.master_key(&bob.user);
    // The gateway notices it in a sync.
    world.sync(&alice);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert_eq!(registered(&alice, &chat), genuine, "the registration stays");

    // After the app was closed as well.
    world.restart(&mut alice);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert_eq!(registered(&alice, &chat), genuine);

    world.confirm(&alice, &bob.user);
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
    assert_eq!(registered(&alice, &chat), swapped);
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer_master_key"], written(&swapped));
}

/// What the app tells the user of it has a time.
#[test]
fn a_chat_knows_when_the_identity_changed() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    // Her server knows it better than her phone.
    world.set_clock(&alice, 60);
    let changed = |alice: &Phone| alice.view(&chat).unwrap().identity_changed;
    assert_eq!(changed(&alice), None);
    for _ in 0..2 {
        world.pass(DAY);
        world.server.replace_identity(&bob.user).unwrap();
        world.sync(&alice);
        let found = world.clock.now();
        assert_eq!(changed(&alice), Some(found));
        // Another look finds the same.
        world.pass(DAY);
        world.check_peer(&alice, &chat).unwrap();
        assert!(has_checked(&alice));
        world.restart(&mut alice);
        assert_eq!(changed(&alice), Some(found));
        world.confirm(&alice, &bob.user);
        assert_eq!(changed(&alice), None);
    }
}

/// The same when the account asks again under another identity.
#[test]
fn a_request_knows_when_the_identity_changed() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    world.delete(&alice, &chat).unwrap();
    world.set_clock(&alice, 60);
    world.sync(&bob);
    world.delete(&bob, &chat).unwrap();
    world.pass(DAY);
    reset(&mut world, &bob);
    let chat = world.request(&bob, &alice);
    let found = world.clock.now();
    assert_eq!(alice.view(&chat).unwrap().identity_changed, Some(found));
}

#[test]
fn a_peer_is_checked_once_a_day_unless_something_hints_at_a_change() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    alice.network.take_calls();
    for opened_after in [Duration::ZERO, DAY - SECOND] {
        world.pass(opened_after);
        world.check_peer(&alice, &chat).unwrap();
        assert!(!has_checked(&alice));
    }
    world.restart(&mut alice);
    world.check_peer(&alice, &chat).unwrap();
    assert!(!has_checked(&alice), "nor because the app was opened again");
    world.pass(SECOND);
    world.check_peer(&alice, &chat).unwrap();
    assert!(has_checked(&alice));
    world.check_peer(&alice, &chat).unwrap();
    assert!(!has_checked(&alice));

    alice.identity.devices_changed(&bob.user);
    world.run();
    assert!(has_checked(&alice));
}

#[test]
fn a_change_that_another_module_found_counts() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    alice.network.take_calls();
    world.server.replace_identity(&bob.user).unwrap();
    world.check_elsewhere(&alice, &bob.user);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    world.confirm(&alice, &bob.user);

    // Also when the app ended before the engine heard of it.
    world.close(&mut alice);
    world.server.replace_identity(&bob.user).unwrap();
    world.check_elsewhere(&alice, &bob.user);
    world.open(&mut alice);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert!(!has_checked(&alice));

    // What the user confirmed was looked at just then.
    world.confirm(&alice, &bob.user);
    world.restart(&mut alice);
    world.check_peer(&alice, &chat).unwrap();
    assert!(!has_checked(&alice));
}

#[test]
fn a_slow_check_does_not_undo_what_happened_meanwhile() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    for confirmed in [true, false] {
        world.pass(DAY);
        let answer = alice.network.hold_answer(Call::CheckContact);
        world.check_peer(&alice, &chat).unwrap();
        world.server.replace_identity(&bob.user).unwrap();
        world.check_elsewhere(&alice, &bob.user);
        if confirmed {
            world.confirm(&alice, &bob.user);
        }
        let alerts = alice.view(&chat).unwrap().alerts;
        assert_eq!(alerts.is_empty(), confirmed);
        answer.open();
        world.run();
        assert_eq!(alice.view(&chat).unwrap().alerts, alerts);
    }
}

#[test]
fn a_request_does_not_go_to_an_identity_that_took_the_place_of_the_peers() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // The room is there, and before the request goes out the server shows
    // its own identity and device for Bob.
    let down = Fault::Refused(UsirError::network("down"));
    alice.network.fault(Call::SendToDevice, down);
    let chat = world.start(&alice, start_with(&bob.user, "for Bob only")).unwrap();
    let impostor = world.server.replace_identity(&bob.user).unwrap();
    let impostor = world.phone_on(Arc::new(impostor));
    alice.network.take_calls();
    world.pass(DAY);
    world.sync(&impostor);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert!(!alice.network.take_calls().contains(&Call::SendToDevice));
    assert_eq!(world.kept(&impostor, "request/"), Vec::<String>::new());

    // The user says that this is Bob: his new device gets it.
    world.confirm(&alice, &bob.user);
    world.sync(&impostor);
    assert_eq!(impostor.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn an_identity_swapped_right_after_the_check_does_not_get_the_request() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let devices = alice.network.hold(Call::Devices);
    let chat = world.start(&alice, start_with(&bob.user, "for Bob only")).unwrap();
    let impostor = world.server.replace_identity(&bob.user).unwrap();
    let impostor = world.phone_on(Arc::new(impostor));
    devices.open();
    world.run();
    world.sync_all(&[&alice, &impostor]);
    assert_eq!(world.kept(&impostor, "request/"), Vec::<String>::new());
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
}

#[test]
fn a_changed_identity_stands_in_the_way_of_starting_and_accepting() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // Bob keeps a chat with Alice that is over, and so her identity.
    let over = world.chat(&bob, &alice);
    world.delete(&alice, &over).unwrap();
    world.sync_all(&[&alice, &bob]);
    let impostor = world.server.replace_identity(&alice.user).unwrap();
    let impostor = world.phone_on(Arc::new(impostor));

    let error = world.start(&bob, start(&alice.user)).unwrap_err();
    assert_eq!(
        (error.kind, error.code.as_str()),
        (ErrorKind::Conflict, codes::IDENTITY_UNCONFIRMED)
    );
    let chat = world.request(&impostor, &bob);
    assert_eq!(bob.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    bob.network.take_calls();
    let error = world.accept(&bob, &chat).unwrap_err();
    assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming), "nothing was answered");
    assert!(!bob.network.take_calls().contains(&Call::Join));

    world.confirm(&bob, &alice.user);
    assert_eq!(bob.view(&chat).unwrap().alerts, []);
    world.accept(&bob, &chat).unwrap();
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
}

#[test]
fn deleting_a_chat_does_not_make_the_peer_a_stranger() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    // The server makes Bob look as if he had left, so Alice deletes the chat
    // and starts another one.
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    world.delete(&alice, &chat).unwrap();
    let impostor = world.server.replace_identity(&bob.user).unwrap();
    let impostor = world.phone_on(Arc::new(impostor));
    world.restart(&mut alice);
    let error = world.start(&alice, start(&bob.user)).unwrap_err();
    assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
    let chat = world.request(&impostor, &alice);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    world.decline(&alice, &chat).unwrap();

    world.confirm(&alice, &bob.user);
    world.restart(&mut alice);
    world.chat(&alice, &impostor);
}

#[test]
fn an_identity_that_the_user_met_before_there_was_a_chat_counts() {
    for in_person in [true, false] {
        let mut world = World::new();
        let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
        if in_person {
            world.verify(&alice, &bob);
        } else {
            world.check_elsewhere(&alice, &bob.user);
            world.confirm(&alice, &bob.user);
        }
        world.restart(&mut alice);
        let impostor = world.server.replace_identity(&bob.user).unwrap();
        let impostor = world.phone_on(Arc::new(impostor));
        let error = world.start(&alice, start(&bob.user)).unwrap_err();
        assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
        assert!(!alice.network.take_calls().contains(&Call::CreateRoom));
        let chat = world.request(&impostor, &alice);
        assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
        let error = world.accept(&alice, &chat).unwrap_err();
        assert_eq!(error.code, codes::IDENTITY_UNCONFIRMED);
    }
}

#[test]
fn what_the_user_confirmed_just_now_counts_at_once() {
    // The user confirms the new identity and goes on in the same moment.
    let confirm_then = |phone: &Phone, user: &UserId| {
        let (identity, user) = (phone.identity.clone(), user.clone());
        async move {
            let check = identity.check_contact(&user).await.unwrap();
            identity.confirm_contact(&user, &check.shown().unwrap()).await.unwrap();
        }
    };
    for accept in [true, false] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        world.verify(&alice, &bob);
        let new = world.server.replace_identity(&bob.user).unwrap();
        let new = world.phone_on(Arc::new(new));
        let (engine, confirmed) = (alice.engine(), confirm_then(&alice, &bob.user));
        let expected = world.master_key(&bob.user);
        if accept {
            let chat = world.request(&new, &alice);
            assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
            world.call(async move {
                confirmed.await;
                engine.accept(&chat, false).await.unwrap();
            });
        } else {
            let user = bob.user.clone();
            world.call(async move {
                confirmed.await;
                assert_eq!(engine.registered(user.clone()).await, Ok(Registered::Key(expected)));
                engine.start_chat(start(&user)).await.unwrap();
            });
        }
    }
}

#[test]
fn other_modules_learn_whom_the_user_goes_by() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let registered = |world: &mut World, alice: &Phone| {
        let (engine, user) = (alice.engine(), bob.user.clone());
        world.call(async move { engine.registered(user).await.unwrap() })
    };
    let genuine = world.master_key(&bob.user);
    assert_eq!(registered(&mut world, &alice), Registered::Nothing);

    // He asks: that is what this phone saw first, and no more.
    let chat = world.request(&bob, &alice);
    assert_eq!(registered(&mut world, &alice), Registered::Asked(genuine.clone()));
    world.decline(&alice, &chat).unwrap();
    world.sync(&bob);
    assert_eq!(registered(&mut world, &alice), Registered::Nothing);

    // She starts a chat, or accepts his: from then on, whatever the server
    // shows and also without the chat.
    let chat = world.chat(&bob, &alice);
    assert_eq!(registered(&mut world, &alice), Registered::Key(genuine.clone()));
    world.server.replace_identity(&bob.user).unwrap();
    world.check_elsewhere(&alice, &bob.user);
    assert_eq!(registered(&mut world, &alice), Registered::Key(genuine.clone()));
    world.delete(&alice, &chat).unwrap();
    world.restart(&mut alice);
    assert_eq!(registered(&mut world, &alice), Registered::Key(genuine.clone()));
    world.confirm(&alice, &bob.user);
    let new = world.master_key(&bob.user);
    assert_ne!(new, genuine);
    assert_eq!(registered(&mut world, &alice), Registered::Key(new));
}

#[test]
fn an_account_that_only_asked_stays_a_stranger() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&bob, &alice);
    world.decline(&alice, &chat).unwrap();
    assert_eq!(world.kept(&alice, ""), Vec::<String>::new());
    let new = world.server.replace_identity(&bob.user).unwrap();
    let new = world.phone_on(Arc::new(new));
    let chat = world.request(&new, &alice);
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
}

/// A phone whose account is a key identity that has not declared itself.
fn undeclared_phone(world: &mut World) -> Phone {
    // The account ID comes from the key, so the key is there first.
    let setup = world.device("setup");
    let maker = world.phone_on(setup).identity.clone();
    let made = world.call(async move {
        let made = maker.create_key_identity("hs1.usir.test", MnemonicLanguage::English);
        made.await.unwrap()
    });
    let device = world.device(made.identity.user_id.localpart().unwrap());
    let phone = world.key_phone_on(device, made.mnemonic.expose());
    assert_eq!(phone.user, made.identity.user_id);
    phone
}

/// The same with its declaration published.
pub fn key_phone(world: &mut World) -> Phone {
    let phone = undeclared_phone(world);
    declare(world, &phone);
    phone
}

fn declare(world: &mut World, phone: &Phone) {
    let identity = phone.identity.clone();
    world.call(async move {
        identity.publish_declaration().await.unwrap();
        // The storage that its seed opens is there by now.
        identity.set_up_record_key(None).await.unwrap();
    });
}

/// The user of `phone` rotates the key, all steps of it.
pub fn rotate(world: &mut World, phone: &Phone) {
    begin_rotation(world, phone);
    finish_rotation(world, phone);
}

/// The server has the new key, and nobody else knows of it yet.
pub fn begin_rotation(world: &mut World, phone: &Phone) {
    let identity = phone.identity.clone();
    world.call(async move { identity.rotate_key(MnemonicLanguage::English).await.unwrap() });
}

/// The steps that come after that.
pub fn finish_rotation(world: &mut World, phone: &Phone) {
    world.reset_identity(&phone.client());
    let (identity, made) = (phone.identity.clone(), world.master_key(&phone.user));
    world.call(async move { identity.store_cross_signing_keys(&made).await.unwrap() });
    declare(world, phone);
    phone.identity.finish_rotation().unwrap();
}

/// What the peer record keeps of the declaration of `phone`.
fn declared(world: &World, phone: &Phone) -> [Value; 2] {
    match world.identities.declaration(&phone.user) {
        Some(FakeDeclaration::Signed { chain, ts, .. }) => {
            let end = json!({ "key": chain.last().unwrap().as_str(), "length": chain.len() - 1 });
            [end, json!(ts)]
        }
        other => panic!("no declaration: {other:?}"),
    }
}

#[test]
fn a_key_identity_that_was_rotated_is_registered_anew_once_the_user_confirms_it() {
    let mut world = World::new();
    let alice = world.phone("alice");
    let bob = key_phone(&mut world);
    let chat = world.chat(&alice, &bob);
    let kept = |world: &mut World| {
        let record = world.peer_record(&alice, &chat).unwrap();
        [record["chain_end"].clone(), record["declaration_ts"].clone()]
    };
    let before = declared(&world, &bob);
    assert_eq!(before[0]["length"], 0);
    assert_eq!(kept(&mut world), before);

    // With a rotation comes a new cross-signing identity.
    world.pass(DAY);
    rotate(&mut world, &bob);
    world.check_peer(&alice, &chat).unwrap();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert_eq!(kept(&mut world), before);

    world.confirm(&alice, &bob.user);
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
    let after = declared(&world, &bob);
    assert_eq!(after[0]["length"], 1);
    assert_eq!(kept(&mut world), after);
    let master_key = world.master_key(&bob.user);
    assert_eq!(registered(&alice, &chat), master_key);
}

#[test]
fn a_key_identity_whose_declaration_fails_is_refused() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let genuine = world.identities.declaration(&bob.user);
    let forged = FakeDeclaration::Invalid {
        reason: "bad_signature".to_owned(),
    };
    for declaration in [Some(forged.clone()), None] {
        world.identities.set_declaration(&bob.user, declaration);
        let error = world.start(&alice, start(&bob.user)).unwrap_err();
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Forbidden, codes::IDENTITY_REFUSED)
        );
    }
    world.identities.set_declaration(&bob.user, genuine.clone());
    let chat = world.start(&alice, start(&bob.user)).unwrap();

    // While the request waits, a new phone of his does not get it before
    // the declaration is right again.
    let new = world.second_device(&bob.client());
    let new = world.phone_on(new);
    world.identities.set_declaration(&bob.user, Some(forged));
    world.pass(DAY);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityRefused]);
    world.sync(&new);
    assert_eq!(new.chats(), []);
    world.identities.set_declaration(&bob.user, genuine);
    world.pass(DAY);
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
    world.sync(&new);
    assert_eq!(new.state(&chat), Some(ChatState::Incoming));
}

/// Bob resets his encryption identity on the phone `bob`, whose declaration
/// still names the former one until he declares himself again.
pub fn reset(world: &mut World, bob: &Phone) {
    world.reset_identity(&bob.client());
}

#[test]
fn a_declaration_behind_a_new_identity_is_a_warning_only_after_a_minute() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    alice.network.take_calls();
    let alerts = |phone: &Phone| phone.view(&chat).unwrap().alerts;

    // The usual reset: his app declares the new identity a moment later.
    reset(&mut world, &bob);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    world.pass(4 * SECOND);
    declare(&mut world, &bob);
    world.pass(SECOND);
    assert_eq!(alerts(&alice), [ChatAlert::IdentityChanged]);
    assert_eq!(checks(&alice), 2);
    world.confirm(&alice, &bob.user);
    assert_eq!(alerts(&alice), []);

    // This time it does not, or the server keeps it back. Opening the app
    // again gives it no more time.
    reset(&mut world, &bob);
    alice.identity.devices_changed(&bob.user);
    world.run();
    world.pass(MINUTE / 2);
    world.restart(&mut alice);
    assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    world.pass(MINUTE / 2);
    assert_eq!(alerts(&alice), [ChatAlert::IdentityRefused]);
    world.restart(&mut alice);
    assert_eq!(alerts(&alice), [ChatAlert::IdentityRefused]);
    world.pass(DAY);
    assert_eq!(checks(&alice), 0);

    // Once it is there, opening the chat finds it.
    declare(&mut world, &bob);
    world.check_peer(&alice, &chat).unwrap();
    assert_eq!(alerts(&alice), [ChatAlert::IdentityChanged]);
    assert_eq!(checks(&alice), 1);
}

#[test]
fn a_new_declaration_is_looked_for_again_and_again_for_a_minute() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    reset(&mut world, &bob);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert!(has_checked(&alice));
    let looks = (1..=3600).filter(|_| {
        world.pass(SECOND);
        has_checked(&alice)
    });
    assert_eq!(looks.collect::<Vec<_>>(), [5, 10, 20, 40, 60]);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityRefused]);
}

#[test]
fn what_waits_for_a_new_identity_goes_once_the_user_has_confirmed_it() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    reset(&mut world, &bob);
    alice.identity.devices_changed(&bob.user);
    world.run();
    world.send(&alice, &chat, "one").unwrap();
    world.pass(4 * SECOND);
    declare(&mut world, &bob);
    world.pass(SECOND);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), []);
    world.confirm(&alice, &bob.user);
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), [("alice".to_owned(), "one".to_owned())]);
}

/// The server removes the declaration with the account, and takes the account
/// out of its chats after that.
#[test]
fn whoever_deleted_their_account_is_gone_and_no_impostor() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    world.identities.set_declaration(&bob.user, None);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityRefused]);
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    let view = alice.view(&chat).unwrap();
    assert_eq!((view.state, view.alerts), (ChatState::PeerLeft, vec![]));
}

/// Alice accepted the request while Bob changed his identity, and her app
/// ended before it had an answer.
#[test]
fn an_accepted_request_waits_no_longer_than_for_the_declaration() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.start(&bob, start(&alice.user)).unwrap();
    reset(&mut world, &bob);
    world.sync(&alice);
    let check = alice.network.hold(Call::CheckContact);
    let accepting = alice.accepting(&chat);
    world.begin(accepting);
    world.close(&mut alice);
    check.open();
    world.open(&mut alice);
    world.pass(4 * SECOND);
    declare(&mut world, &bob);
    assert_eq!(alice.state(&chat), Some(ChatState::Incoming));
    world.pass(SECOND);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

#[test]
fn an_app_that_was_closed_looks_for_the_declaration_before_it_warns() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    let alerts = |phone: &Phone| phone.view(&chat).unwrap().alerts;
    reset(&mut world, &bob);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    world.close(&mut alice);
    declare(&mut world, &bob);
    world.pass(DAY);
    let check = alice.network.hold(Call::CheckContact);
    world.open(&mut alice);
    assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    check.open();
    world.run();
    assert_eq!(alerts(&alice), [ChatAlert::IdentityChanged]);
}

/// Alice's old phone wrote the backup while Bob changed his identity. What it
/// checked did not come with the chat.
#[test]
fn a_chat_from_a_backup_looks_for_the_declaration_that_it_waited_for() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    let alerts = |phone: &Phone| phone.view(&chat).unwrap().alerts;
    reset(&mut world, &bob);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    let rows = world.backup(&alice);
    declare(&mut world, &bob);
    let mut alice = world.blank_phone(alice, &[&bob]);
    world.import(&mut alice, &rows, ImportSource::File);
    world.sync(&alice);
    assert_eq!(alerts(&alice), [ChatAlert::IdentityChanged]);
}

#[test]
fn a_blocked_peer_is_not_looked_at_until_it_is_unblocked() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    let alerts = |phone: &Phone| phone.view(&chat).unwrap().alerts;
    // She blocks him while he changes his identity.
    reset(&mut world, &bob);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    world.block(&alice, &bob.user).unwrap();
    declare(&mut world, &bob);
    alice.network.take_calls();
    world.pass(DAY);
    alice.identity.devices_changed(&bob.user);
    world.run();
    world.check_peer(&alice, &chat).unwrap();
    assert_eq!(alice.network.take_calls(), [], "his server could notice");
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(checks(&alice), 1);
    assert_eq!(alerts(&alice), [ChatAlert::IdentityChanged]);
}

#[test]
fn a_requester_that_changes_its_identity_is_checked_once_more() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.start(&bob, start(&alice.user)).unwrap();
    reset(&mut world, &bob);
    world.sync(&alice);
    let alerts = |phone: &Phone| phone.view(&chat).unwrap().alerts;
    assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    assert_eq!(checks(&alice), 1);
    // His server could go on failing the check for as long as this phone
    // tries, and see when it is online.
    for _ in 0..100 {
        alice
            .network
            .fault(Call::CheckContact, Fault::Refused(UsirError::network("down")));
    }
    world.pass(DAY);
    assert_eq!(checks(&alice), 1);
    for _ in 0..3 {
        world.restart(&mut alice);
        world.pass(DAY);
        assert_eq!(checks(&alice), 0);
        assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating]);
    }
    declare(&mut world, &bob);
    world.accept(&alice, &chat).unwrap();
    assert_eq!(alerts(&alice), []);
}

#[test]
fn a_chat_does_not_start_while_the_peer_changes_its_identity() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let asked = world.start(&bob, start(&alice.user)).unwrap();
    reset(&mut world, &bob);
    let carol = world.phone("carol");
    let error = world.start(&carol, start(&bob.user)).unwrap_err();
    assert_eq!(
        (error.kind, error.code.as_str(), error.retry_after_ms),
        (ErrorKind::Unavailable, codes::IDENTITY_UPDATING, Some(5_000))
    );
    world.pass(MINUTE);
    let error = world.start(&carol, start(&bob.user)).unwrap_err();
    assert_eq!(error.code, codes::IDENTITY_REFUSED);

    // His request from before shows, and cannot be accepted yet either.
    world.sync(&alice);
    let updating = [ChatAlert::IdentityUpdating];
    assert_eq!(alice.view(&asked).map(|view| view.alerts), Some(updating.into()));
    let error = world.accept(&alice, &asked).unwrap_err();
    assert_eq!(error.code, codes::IDENTITY_UPDATING);
    assert_eq!(alice.state(&asked), Some(ChatState::Incoming));
    declare(&mut world, &bob);
    world.start(&carol, start(&bob.user)).unwrap();
    world.pass(MINUTE);
    assert_eq!(alice.view(&asked).unwrap().alerts, []);
    world.accept(&alice, &asked).unwrap();
}

#[test]
fn a_key_identity_without_a_declaration_has_to_be_verified_in_person() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), undeclared_phone(&mut world));
    let error = world.start(&alice, start(&bob.user)).unwrap_err();
    assert_eq!(error.code, codes::IDENTITY_REFUSED);
    world.verify(&alice, &bob);
    let chat = world.chat(&alice, &bob);
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record.get("chain_end"), None);
    assert_eq!(record.get("declaration_ts"), None);

    // The first declaration counts, as at the first contact.
    declare(&mut world, &bob);
    world.pass(DAY);
    world.check_peer(&alice, &chat).unwrap();
    assert_eq!(alice.view(&chat).unwrap().alerts, []);
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(
        [record["chain_end"].clone(), record["declaration_ts"].clone()],
        declared(&world, &bob)
    );
}

#[test]
fn the_peer_record_waits_for_the_record_key() {
    let mut world = World::new();
    let (first, bob) = (world.phone("alice"), world.phone("bob"));
    let device = world.second_device(&first.client());
    let alice = world.phone_without_record_key(device);
    let chat = world.chat(&alice, &bob);
    world.pass(DAY);
    assert_eq!(world.server_record(&alice, &chat), None);
    world.give_record_key(&alice);
    assert!(world.peer_record(&alice, &chat).is_some());
}

#[test]
fn the_peer_records_are_written_again_under_another_record_key() {
    let mut world = World::new();
    let (mut alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let chat = world.chat(&alice, &bob);
    let asked = world.start(&alice, start(&carol.user)).unwrap();
    let dave = world.phone("dave");
    let unanswered = world.request(&dave, &alice);
    let written = |world: &mut World, phone: &Phone| {
        [&chat, &asked, &unanswered].map(|chat| world.server_record(phone, chat).map(|sealed| sealed["kid"].clone()))
    };
    let before = written(&mut world, &alice);
    assert!(before[0].is_some());
    assert_eq!(before[0], before[1]);
    // A request that waits for an answer is nobody's record yet.
    assert_eq!(before[2], None);

    world.start_over(&alice);
    let after = written(&mut world, &alice);
    assert_ne!(after[0], before[0]);
    assert_eq!([&after[1], &after[2]], [&after[0], &None]);
    for (chat, peer) in [(&chat, &bob), (&asked, &carol)] {
        let record = world.peer_record(&alice, chat).unwrap();
        assert_eq!(record["peer"], json!(peer.user));
    }

    // Offline, it still knows what it owes after a restart.
    alice
        .network
        .fault(Call::WriteRecord, Fault::Refused(UsirError::network("down")));
    alice
        .network
        .fault(Call::WriteRecord, Fault::Refused(UsirError::network("down")));
    world.start_over(&alice);
    assert_eq!(written(&mut world, &alice), after);
    world.restart(&mut alice);
    world.pass(MINUTE);
    let last = written(&mut world, &alice);
    assert_ne!(last[0], after[0]);
    assert_eq!([&last[1], &last[2]], [&last[0], &None]);
}

/// The phone does not hear that the server has taken it.
#[test]
fn a_peer_record_that_is_there_is_not_written_again() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    alice.network.fault(Call::WriteRecord, Fault::AnswerLost);
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    let written = world.server_record(&alice, &chat);
    assert!(written.is_some());
    alice.network.take_calls();
    world.pass(MINUTE);
    assert_eq!(alice.network.take_calls(), [Call::ReadRecord]);
    assert_eq!(world.server_record(&alice, &chat), written);
}

/// The user confirms another identity while the record of the last one is on
/// its way.
#[test]
fn the_peer_record_names_the_identity_that_was_confirmed_last() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    let answer = alice.network.hold_answer(Call::WriteRecord);
    for _ in 0..2 {
        confirm_another(&mut world, &alice, &bob);
    }
    answer.open();
    world.run();
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer_master_key"], written(&world.master_key(&bob.user)));
}

/// Bob resets his identity, and the user of `phone` confirms the new one.
fn confirm_another(world: &mut World, phone: &Phone, bob: &Phone) {
    world.pass(SECOND);
    reset(world, bob);
    world.check_elsewhere(phone, &bob.user);
    world.confirm(phone, &bob.user);
}

/// The account has two phones while it moves from one to the other.
#[test]
fn a_later_record_of_another_phone_stays() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    let other = world.second_phone(&alice);
    world.sync(&other);
    // This one is about to look what is there.
    let gate = alice.network.hold(Call::ReadRecord);
    confirm_another(&mut world, &alice, &bob);
    confirm_another(&mut world, &other, &bob);
    let last = world.server_record(&other, &chat);
    gate.open();
    world.run();
    assert_eq!(world.server_record(&alice, &chat), last);
    let record = world.peer_record(&alice, &chat).unwrap();
    assert_eq!(record["peer_master_key"], written(&world.master_key(&bob.user)));
}

/// The identity provider says it when the record key changes. When nobody was
/// listening, a start finds out, but not each of them.
#[test]
fn a_start_compares_the_record_key_once_a_day() {
    let mut world = World::new();
    let mut alice = world.phone("alice");
    assert_eq!(alice.network.take_seals(), 1);
    let start_after = |world: &mut World, phone: &mut Phone, closed: Duration| {
        world.close(phone);
        world.pass(closed);
        world.open(phone);
        phone.network.take_seals()
    };
    assert_eq!(start_after(&mut world, &mut alice, MINUTE), 0);
    assert_eq!(start_after(&mut world, &mut alice, DAY), 1);
    assert_eq!(start_after(&mut world, &mut alice, MINUTE), 0);
}

#[test]
fn a_record_that_was_sealed_before_the_key_changed_is_written_again() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // Sealed and on its way, or on the server while the answer takes its
    // time.
    for held in [Network::hold, Network::hold_answer] {
        let gate = held(&alice.network, Call::WriteRecord);
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        world.start_over(&alice);
        gate.open();
        world.run();
        assert!(world.peer_record(&alice, &chat).is_some());
        world.delete(&alice, &chat).unwrap();
    }
}
