// SPDX-License-Identifier: AGPL-3.0-only

//! Whom the user blocks, as the account's server has it.

use std::collections::BTreeSet;
use std::time::Duration;

use usir_dm::delivery::OutgoingState;
use usir_dm::engine::ChatState;
use usir_dm::events::RECEIPT;
use usir_types::archive::ImportSource;
use usir_types::{ConversationId, ErrorKind, UserId, UsirError};

use crate::network::{Call, Fault};
use crate::world::{self, Phone, World, said, through_server};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Alice and Bob in a chat, and both phones have synced since.
fn talking() -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = world::talking();
    world.sync_all(&[&alice, &bob]);
    bob.network.take_calls();
    (world, alice, bob, chat)
}

/// The accounts of these phones.
fn users<const N: usize>(phones: [&Phone; N]) -> BTreeSet<UserId> {
    phones.map(|phone| phone.user.clone()).into()
}

/// How often `phone` did `call` since the last time.
fn did(phone: &Phone, call: Call) -> usize {
    phone
        .network
        .take_calls()
        .into_iter()
        .filter(|made| *made == call)
        .count()
}

#[test]
fn the_server_hears_whom_the_user_blocks() {
    let mut world = World::new();
    let [mut alice, bob, carol] = ["alice", "bob", "carol"].map(|name| world.phone(name));
    world.block(&alice, &bob.user).unwrap();
    world.pass(HOUR);
    assert_eq!(world.ignore_list(&alice), None, "there may be a list already");
    world.sync(&alice);
    assert_eq!(world.ignore_list(&alice), Some(users([&bob])));
    world.block(&alice, &carol.user).unwrap();
    assert_eq!(world.ignore_list(&alice), Some(users([&bob, &carol])));
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(world.ignore_list(&alice), Some(users([&carol])));
    world.unblock(&alice, &carol.user).unwrap();
    assert_eq!(world.ignore_list(&alice), Some(users([])));

    assert_eq!(did(&alice, Call::WriteIgnoreList), 4);
    world.sync(&alice);
    world.restart(&mut alice);
    world.sync(&alice);
    world.pass(DAY);
    assert_eq!(did(&alice, Call::WriteIgnoreList), 0, "nothing changed");
}

#[test]
fn a_new_phone_blocks_from_its_first_sync_on() {
    let (mut world, alice, bob, chat) = talking();
    world.block(&bob, &alice.user).unwrap();
    let bob = world.blank_phone(bob, &[&alice]);
    assert_eq!(world.blocks(&bob), []);
    world.sync(&alice);
    world.send(&alice, &chat, "Are you there?").unwrap();
    // Another app put the account itself there, and what is no account at all.
    let broken = ["", "@", "alice", "alice:one.test", "@alice", "@alice:", "@:one.test"].map(UserId::new);
    let listed: Vec<&UserId> = [&alice.user, &bob.user].into_iter().chain(&broken).collect();
    world.write_ignore_list(&bob, &listed);
    world.sync(&bob);
    let blocks = world.blocks(&bob);
    let [block] = &blocks[..] else {
        panic!("{blocks:?}");
    };
    assert_eq!((&block.user, &block.name, block.shown), (&alice.user, &None, true));
    assert_eq!(world.ignore_list(&bob), Some(users([&alice])));
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    world.pass(HOUR);
    assert_eq!(did(&bob, Call::FillGap), 0);

    world.unblock(&bob, &alice.user).unwrap();
    assert_eq!(world.ignore_list(&bob), Some(users([])));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
    assert_eq!(world.unread(&bob, &chat), 1);
}

/// The server leaves out what an account on the list wrote, and does not say
/// so: whoever asks before it has the new list takes the rest for all.
#[test]
fn an_unblocked_peer_is_heard_once_the_server_knows() {
    let gone = Fault::Refused(UsirError::network("gone"));
    for (fault, restarts) in [
        (None, false),
        (None, true),
        (Some(gone.clone()), false),
        (Some(Fault::AnswerLost), true),
    ] {
        let (mut world, alice, mut bob, chat) = talking();
        // The receipt for the first one did not go before the block.
        world.send(&alice, &chat, "Zero").unwrap();
        bob.network.fault(Call::SendToDevice, gone.clone());
        world.sync(&bob);
        world.block(&bob, &alice.user).unwrap();
        world.sync(&bob);
        let sent = ["One", "Two"].map(|text| world.send(&alice, &chat, text).unwrap());
        world.sync_all(&[&alice, &bob]);
        bob.network.take_calls();
        bob.network.take_to_devices();
        let gate = fault.is_none().then(|| bob.network.hold(Call::WriteIgnoreList));
        if let Some(fault) = fault.clone() {
            bob.network.fault(Call::WriteIgnoreList, fault);
        }
        world.unblock(&bob, &alice.user).unwrap();
        assert_eq!(did(&bob, Call::FillGap), 0, "{fault:?}, {restarts}");
        let told = bob.network.take_to_devices();
        assert!(
            told.iter().all(|(kind, _)| kind != RECEIPT),
            "she would send it all again: {told:?}"
        );
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Zero")]));
        if restarts {
            world.restart(&mut bob);
        }
        if let Some(gate) = gate {
            gate.open();
        }
        world.pass(MINUTE);
        assert_eq!(did(&bob, Call::FillGap), 1, "{fault:?}, {restarts}");
        assert_eq!(world.ignore_list(&bob), Some(users([])));
        let everything = ["Zero", "One", "Two"].map(|text| ("alice", text));
        assert_eq!(world.messages(&bob, &chat), said(&everything));
        assert_eq!(world.unread(&bob, &chat), 3);
        world.sync(&alice);
        for message in &sent {
            let delivered = through_server(OutgoingState::Delivered);
            assert_eq!(world.outgoing(&alice, &chat, message), delivered);
        }
    }
}

/// While the user blocks the peer, the server says that it has no such
/// message.
#[test]
fn a_message_that_waits_for_its_key_outlives_a_block() {
    for key_comes_first in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        bob.network.hold_keys();
        world.send(&alice, &chat, "Hello").unwrap();
        world.sync(&bob);
        assert_eq!(world.kept(&bob, "later/").len(), 1);
        world.block(&bob, &alice.user).unwrap();
        world.pass(HOUR);
        assert_eq!(world.kept(&bob, "later/"), Vec::<String>::new());
        if key_comes_first {
            bob.network.bring_keys();
        }
        world.unblock(&bob, &alice.user).unwrap();
        if !key_comes_first {
            assert_eq!(world.messages(&bob, &chat), []);
            bob.network.bring_keys();
            world.pass(HOUR);
        }
        assert_eq!(
            world.messages(&bob, &chat),
            said(&[("alice", "Hello")]),
            "{key_comes_first}"
        );
    }
}

#[test]
fn what_somebody_else_wrote_to_the_list_goes() {
    let (mut world, alice, mut bob, chat) = talking();
    world.write_ignore_list(&bob, &[&alice.user]);
    world.send(&alice, &chat, "Are you there?").unwrap();
    world.sync(&bob);
    world.pass(HOUR);
    assert_eq!(world.messages(&bob, &chat), [], "nothing tells the phone");
    world.restart(&mut bob);
    assert_eq!(world.ignore_list(&bob), Some(users([])));
    assert_eq!(world.blocks(&bob), []);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
}

#[test]
fn the_first_sync_undoes_nothing_that_the_user_did_before() {
    let mut world = World::new();
    let [alice, bob, carol, dave] = ["alice", "bob", "carol", "dave"].map(|name| world.phone(name));
    let chat = world.chat(&alice, &bob);
    for user in [&alice.user, &carol.user] {
        world.block(&bob, user).unwrap();
    }
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[&alice]);
    world.sync(&alice);
    world.send(&alice, &chat, "Are you there?").unwrap();
    world.unblock(&bob, &alice.user).unwrap();
    world.block(&bob, &dave.user).unwrap();
    world.pass(HOUR);
    assert_eq!(world.ignore_list(&bob), Some(users([&alice, &carol])));
    world.sync(&bob);
    assert_eq!(world.blocked(&bob), users([&carol, &dave]));
    assert_eq!(world.ignore_list(&bob), Some(users([&carol, &dave])));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
}

/// The server's list has no names, and does not say that the app may not show
/// an account.
#[test]
fn a_backup_says_as_whom_the_user_knew_a_blocked_account() {
    let (mut world, alice, bob, _) = talking();
    let block_as = |world: &mut World, bob: &Phone, name: &str| {
        let (engine, user, name) = (bob.engine(), alice.user.clone(), Some(name.to_owned()));
        world.call(async move { engine.block(user, name, false).await.unwrap() });
        world.blocks(bob)
    };
    let known = block_as(&mut world, &bob, "Ali");
    let rows = world.backup(&bob);
    let mut bob = world.blank_phone(bob, &[&alice]);
    world.sync(&bob);
    assert_ne!(world.blocks(&bob), known);
    world.import(&mut bob, &rows, ImportSource::File);
    assert_eq!(world.blocks(&bob), known);

    // What this phone knows itself stays.
    world.unblock(&bob, &alice.user).unwrap();
    let known = block_as(&mut world, &bob, "Alice");
    world.import(&mut bob, &rows, ImportSource::File);
    assert_eq!(world.blocks(&bob), known);
}

#[test]
fn a_server_that_refuses_the_list_is_asked_again_later() {
    let (mut world, alice, bob, _) = talking();
    for _ in 0..5 {
        let refused = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no");
        bob.network.fault(Call::WriteIgnoreList, Fault::Refused(refused));
    }
    world.block(&bob, &alice.user).unwrap();
    world.pass(10 * MINUTE);
    assert_eq!(did(&bob, Call::WriteIgnoreList), 5);
    assert_eq!(world.ignore_list(&bob), None);
    world.pass(HOUR);
    assert_eq!(world.ignore_list(&bob), Some(users([&alice])));
}

#[test]
fn the_last_word_of_the_user_counts() {
    let (mut world, alice, bob, chat) = talking();
    let carol = world.phone("carol");
    let gate = bob.network.hold(Call::WriteIgnoreList);
    world.block(&bob, &alice.user).unwrap();
    world.unblock(&bob, &alice.user).unwrap();
    world.block(&bob, &carol.user).unwrap();
    gate.open();
    world.run();
    assert_eq!(world.ignore_list(&bob), Some(users([&carol])));
    // The server took the list, and the phone does not know that.
    bob.network.fault(Call::WriteIgnoreList, Fault::AnswerLost);
    world.block(&bob, &alice.user).unwrap();
    assert_eq!(world.ignore_list(&bob), Some(users([&alice, &carol])));
    world.send(&alice, &chat, "Are you there?").unwrap();
    world.sync(&bob);
    world.unblock(&bob, &alice.user).unwrap();
    world.pass(MINUTE);
    assert_eq!(world.ignore_list(&bob), Some(users([&carol])));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
}
