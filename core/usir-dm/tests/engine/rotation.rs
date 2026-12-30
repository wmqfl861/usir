// SPDX-License-Identifier: AGPL-3.0-only

//! Once an account has replaced its key, its phone tells the peers, and
//! theirs look at the account right away.

use std::sync::Arc;
use std::time::Duration;

use usir_dm::engine::{ChatAlert, ChatState};
use usir_types::archive::ImportSource;
use usir_types::identity::{IdentityProvider, OwnDeclaration};
use usir_types::{ConversationId, UserId, UsirError};

use crate::network::{Call, Fault, Gate, Notice};
use crate::peers::{begin_rotation, finish_rotation, key_phone, rotate};
use crate::world::{Phone, World, said, start};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Whom `phone` told since the last time, how often its account had replaced
/// the key by then, and whether a phone of theirs has that.
fn told(phone: &Phone) -> Vec<(UserId, u32, bool)> {
    let notices = phone.network.take_notices().into_iter();
    let tell = |notice: Notice| (notice.to.clone(), notice.rotations, notice.is_taken());
    notices.map(tell).collect()
}

/// The same when all of `phones` have it, and nobody else was told.
fn all(phones: &[&Phone], rotations: u32) -> Vec<(UserId, u32, bool)> {
    let to = |phone: &&Phone| (phone.user.clone(), rotations, true);
    phones.iter().map(to).collect()
}

fn alerts(phone: &Phone, chat: &ConversationId) -> Vec<ChatAlert> {
    phone.view(chat).expect("the chat").alerts
}

fn down() -> Fault {
    Fault::Refused(UsirError::network("down"))
}

#[test]
fn everybody_whom_the_user_wants_to_hear_from_is_told_once() {
    let mut world = World::new();
    let mut alice = key_phone(&mut world);
    let names = ["bob", "carol", "dave", "erin", "frank", "grace"];
    let [bob, carol, dave, erin, frank, grace] = names.map(|name| world.phone(name));
    // Two chats with Bob: both asked at the same time.
    let chats = [
        world.start(&alice, start(&bob.user)),
        world.start(&bob, start(&alice.user)),
    ];
    world.sync_all(&[&alice, &bob]);
    for (phone, chat) in [&bob, &alice].into_iter().zip(chats) {
        world.accept(phone, &chat.unwrap()).unwrap();
    }
    // Carol has not answered yet, and Alice has not answered Dave.
    world.request(&alice, &carol);
    let of_dave = world.request(&dave, &alice);
    let declined = world.request(&alice, &erin);
    world.decline(&erin, &declined).unwrap();
    world.chat(&alice, &frank);
    world.block(&alice, &frank.user).unwrap();
    let over = world.chat(&alice, &grace);
    world.delete(&grace, &over).unwrap();
    world.sync_all(&[&alice, &bob, &erin, &grace]);
    let states = [&declined, &over].map(|chat| alice.state(chat));
    assert_eq!(states, [ChatState::Declined, ChatState::PeerLeft].map(Some));
    assert_eq!(told(&alice), []);

    rotate(&mut world, &alice);
    assert_eq!(told(&alice), all(&[&bob, &carol], 1));
    for _ in 0..3 {
        world.pass(DAY);
        world.restart(&mut alice);
    }
    assert_eq!(told(&alice), []);

    // The others are once that changes.
    world.unblock(&alice, &frank.user).unwrap();
    assert_eq!(told(&alice), all(&[&frank], 1));
    world.accept(&alice, &of_dave).unwrap();
    assert_eq!(told(&alice), all(&[&dave], 1));
}

#[test]
fn whoever_is_asked_afterwards_is_not_told() {
    let mut world = World::new();
    let (mut alice, bob) = (key_phone(&mut world), world.phone("bob"));
    rotate(&mut world, &alice);
    let chat = world.chat(&alice, &bob);
    for _ in 0..2 {
        world.pass(DAY);
        world.restart(&mut alice);
    }
    world.sync(&bob);
    assert_eq!(told(&alice), []);
    assert_eq!(alerts(&bob, &chat), []);
    // Of the next time Bob is.
    rotate(&mut world, &alice);
    assert_eq!(told(&alice), all(&[&bob], 2));
}

/// What was found before is out of date by then, so nothing goes out until
/// the check is over.
#[test]
fn whoever_is_told_looks_at_the_account_at_once() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    rotate(&mut world, &bob);
    let check = alice.network.hold(Call::CheckContact);
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityUpdating]);
    world.send(&alice, &chat, "Is that you?").unwrap();
    assert_eq!(alice.network.take_posts(), []);
    check.open();
    world.run();
    assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
    assert_eq!(alice.network.take_posts(), []);

    world.confirm(&alice, &bob.user);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Is that you?")]));
}

#[test]
fn whoever_knows_it_already_hears_nothing_new() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    rotate(&mut world, &bob);
    world.check_elsewhere(&alice, &bob.user);
    world.confirm(&alice, &bob.user);
    alice.network.take_calls();
    world.sync(&alice);
    assert_eq!(alerts(&alice, &chat), []);
    assert!(!alice.network.take_calls().contains(&Call::CheckContact));
}

#[test]
fn a_server_that_goes_on_showing_the_old_key_is_found_out() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    let other = world.second_phone(&alice);
    let (declaration, identity) = (world.identities.declaration(&bob.user), world.master_key(&bob.user));
    rotate(&mut world, &bob);
    world.identities.set_declaration(&bob.user, declaration);
    world.server.show_identity(&bob.user, &identity).unwrap();
    for phone in [&alice, &other] {
        // Without the notice it is as if nothing had happened.
        world.check_elsewhere(phone, &bob.user);
        assert_eq!(alerts(phone, &chat), []);

        world.sync(phone);
        assert_eq!(alerts(phone, &chat), [ChatAlert::IdentityRefused]);
        world.send(phone, &chat, "Hello").unwrap();
        world.pass(DAY);
        assert_eq!(phone.network.take_posts(), []);
    }
}

#[test]
fn a_notice_that_did_not_arrive_goes_again() {
    let mut world = World::new();
    let (mut alice, bob) = (key_phone(&mut world), world.phone("bob"));
    world.chat(&alice, &bob);
    let (lost, there) = (|n| (bob.user.clone(), n, false), |n| (bob.user.clone(), n, true));
    let faults = [
        (Call::Devices, down(), vec![there(1)]),
        (Call::SendToDevice, down(), vec![lost(2), there(2)]),
        // The server has the first one, which nobody can know.
        (Call::SendToDevice, Fault::AnswerLost, vec![there(3), there(3)]),
    ];
    for (call, fault, expected) in faults {
        alice.network.fault(call, fault);
        rotate(&mut world, &alice);
        world.pass(DAY);
        assert_eq!(told(&alice), expected);
    }

    // Also when the app ends meanwhile.
    alice.network.hold(Call::SendToDevice);
    rotate(&mut world, &alice);
    world.restart(&mut alice);
    assert_eq!(told(&alice), [lost(4), there(4)]);
}

#[test]
fn whoever_is_blocked_before_the_next_try_is_not_told() {
    let mut world = World::new();
    let (alice, bob) = (key_phone(&mut world), world.phone("bob"));
    world.chat(&alice, &bob);
    alice.network.fault(Call::SendToDevice, down());
    rotate(&mut world, &alice);
    assert_eq!(told(&alice), [(bob.user.clone(), 1, false)]);
    world.block(&alice, &bob.user).unwrap();
    world.pass(DAY);
    assert_eq!(told(&alice), []);
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(told(&alice), all(&[&bob], 1));
}

#[test]
fn a_peer_without_a_phone_is_told_once_it_has_one() {
    let mut world = World::new();
    let (alice, bob) = (key_phone(&mut world), world.phone("bob"));
    world.chat(&alice, &bob);
    // The server logs his phone out while the notice is on its way.
    let send = alice.network.hold(Call::SendToDevice);
    rotate(&mut world, &alice);
    world.log_out(&bob.client());
    send.open();
    world.run();
    assert_eq!(told(&alice), [(bob.user.clone(), 1, false)]);
    world.pass(DAY);
    alice.network.take_calls();
    world.pass(DAY);
    assert_eq!(alice.network.take_calls(), [Call::Devices; 24], "once an hour");
    assert_eq!(told(&alice), []);

    let new = world.second_device(&bob.client());
    let bob = world.phone_on(new);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(told(&alice), all(&[&bob], 1));
    world.pass(DAY);
    assert_eq!(told(&alice), []);
}

/// Alice's phone does not hear of the new one: her server says nothing.
#[test]
fn a_new_phone_that_nobody_speaks_of_is_told_within_the_hour() {
    let mut world = World::new();
    let (alice, bob) = (key_phone(&mut world), world.phone("bob"));
    world.chat(&alice, &bob);
    world.log_out(&bob.client());
    rotate(&mut world, &alice);
    world.pass(DAY);
    assert_eq!(told(&alice), []);
    let new = world.second_device(&bob.client());
    let bob = world.phone_on(new);
    assert_eq!(told(&alice), []);
    world.pass(HOUR);
    assert_eq!(told(&alice), all(&[&bob], 1));
}

/// The phone before has it, and one is enough.
#[test]
fn a_peer_that_gets_another_phone_meanwhile_is_told_once() {
    let mut world = World::new();
    let (alice, bob) = (key_phone(&mut world), world.phone("bob"));
    world.chat(&alice, &bob);
    let answer = alice.network.hold_answer(Call::SendToDevice);
    rotate(&mut world, &alice);
    world.second_device(&bob.client());
    alice.network.take_calls();
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert!(alice.network.take_calls().contains(&Call::Devices));
    answer.open();
    world.pass(DAY);
    assert_eq!(told(&alice), all(&[&bob], 1));
}

#[test]
fn the_next_replacement_is_told_as_well() {
    let mut world = World::new();
    let (alice, bob) = (key_phone(&mut world), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    // The key is replaced again before the first notice was answered.
    let answer = alice.network.hold_answer(Call::SendToDevice);
    rotate(&mut world, &alice);
    rotate(&mut world, &alice);
    assert_eq!(told(&alice), all(&[&bob], 1));
    answer.open();
    world.run();
    assert_eq!(told(&alice), all(&[&bob], 2));
    world.sync(&bob);
    assert_eq!(alerts(&bob, &chat), [ChatAlert::IdentityChanged]);

    // While that goes on there is nothing to tell: the profile shows the key
    // before.
    alice.network.fault(Call::SendToDevice, down());
    rotate(&mut world, &alice);
    begin_rotation(&mut world, &alice);
    assert_eq!(told(&alice), [(bob.user.clone(), 3, false)]);
    world.pass(DAY);
    assert_eq!(told(&alice), []);
    finish_rotation(&mut world, &alice);
    assert_eq!(told(&alice), all(&[&bob], 4));
    world.pass(DAY);
    assert_eq!(told(&alice), []);
}

#[test]
fn a_peer_in_doubt_is_told_once_the_user_confirms_it() {
    for passes in [Duration::ZERO, MINUTE, DAY] {
        let mut world = World::new();
        let (alice, bob) = (key_phone(&mut world), world.phone("bob"));
        let chat = world.chat(&alice, &bob);
        let new = world.server.replace_identity(&bob.user).unwrap();
        let new = world.phone_on(Arc::new(new));
        // Alice's phone has not seen that yet.
        rotate(&mut world, &alice);
        world.pass(MINUTE);
        world.sync(&alice);
        assert_eq!(alerts(&alice, &chat), [ChatAlert::IdentityChanged]);
        world.pass(passes);
        assert_eq!(told(&alice), []);
        world.confirm(&alice, &bob.user);
        assert_eq!(told(&alice), all(&[&new], 1));
    }
}

#[test]
fn what_the_user_writes_does_not_wait_for_the_notices() {
    let mut world = World::new();
    let alice = key_phone(&mut world);
    let peers = ["bob", "carol", "dave", "erin", "frank"].map(|name| world.phone(name));
    let chats = peers.each_ref().map(|peer| world.chat(&alice, peer));
    let gates = peers.each_ref().map(|_| alice.network.hold(Call::SendToDevice));
    rotate(&mut world, &alice);
    let mut on_their_way = told(&alice);
    assert_eq!(on_their_way.len(), 2);
    alice.network.take_calls();
    world.send(&alice, &chats[4], "Hello").unwrap();
    assert_eq!(alice.network.take_posts().len(), 1);

    gates.iter().for_each(Gate::open);
    world.run();
    on_their_way.extend(told(&alice));
    let whom: Vec<_> = on_their_way.into_iter().map(|(to, ..)| to).collect();
    assert_eq!(whom, peers.map(|peer| peer.user));
}

/// The user of `old` moves to a new phone, with the key identity.
fn moved(world: &mut World, old: Phone, others: &[&Phone]) -> Phone {
    let before = old.identity.clone();
    let new = world.blank_phone(old, others);
    new.identity.copy_key_identity_from(&before);
    new
}

/// The app of `phone` looks at the user's own profile, as it does after it
/// opens.
fn look_at_profile(world: &mut World, phone: &Phone) {
    let identity = phone.identity.clone();
    let found = world.call(async move { identity.check_own_declaration().await.unwrap() });
    assert_eq!(found, OwnDeclaration::Published);
}

/// Whom the phone before told, a new one cannot know.
#[test]
fn a_new_phone_tells_everybody_once_more() {
    for has_backup in [false, true] {
        let mut world = World::new();
        let (alice, bob) = (key_phone(&mut world), world.phone("bob"));
        let chat = world.chat(&alice, &bob);
        rotate(&mut world, &alice);
        assert_eq!(told(&alice), all(&[&bob], 1));
        world.sync(&bob);
        world.confirm(&bob, &alice.user);

        let rows = world.backup(&alice);
        let mut alice = moved(&mut world, alice, &[&bob]);
        if has_backup {
            world.import(&mut alice, &rows, ImportSource::File);
        }
        world.sync(&alice);
        assert_eq!(alice.state(&chat), Some(ChatState::Active));
        assert_eq!(told(&alice), [], "the profile may not show the key yet");
        look_at_profile(&mut world, &alice);
        assert_eq!(told(&alice), all(&[&bob], 1));
        world.pass(DAY);
        world.restart(&mut alice);
        assert_eq!(told(&alice), []);
        // To Bob it is nothing new.
        world.sync(&bob);
        assert_eq!(alerts(&bob, &chat), []);
    }
}

#[test]
fn a_chat_that_ended_since_the_backup_gets_no_notice() {
    let mut world = World::new();
    let (alice, bob, carol) = (key_phone(&mut world), world.phone("bob"), world.phone("carol"));
    world.chat(&alice, &bob);
    let over = world.chat(&alice, &carol);
    let rows = world.backup(&alice);
    world.delete(&alice, &over).unwrap();
    rotate(&mut world, &alice);
    assert_eq!(told(&alice), all(&[&bob], 1));

    let mut alice = moved(&mut world, alice, &[&bob, &carol]);
    world.import(&mut alice, &rows, ImportSource::File);
    look_at_profile(&mut world, &alice);
    // Which chats are over the phone learns with its first sync.
    assert_eq!(told(&alice), []);
    world.sync(&alice);
    assert_eq!(told(&alice), all(&[&bob], 1));
    world.pass(DAY);
    assert_eq!(told(&alice), []);
}
