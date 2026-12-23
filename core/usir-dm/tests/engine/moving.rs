// SPDX-License-Identifier: AGPL-3.0-only

//! What happened to the chats while their user changed phones: the backup is
//! older, and the first sync of the new phone leaves out the rooms that the
//! account is not in any more.

use usir_dm::engine::ChatState;
use usir_types::ConversationId;
use usir_types::matrix::MatrixGateway;

use crate::network::Call;
use crate::world::{World, room_of, said, start, talking};

#[test]
fn a_request_that_was_withdrawn_meanwhile_is_gone_after_the_first_sync() {
    // The first sync brings nothing at all, or another request.
    for another in [false, true] {
        let mut world = World::new();
        let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
        let chat = world.request(&alice, &bob);
        let backup = bob.disk.copy();
        world.delete(&alice, &chat).unwrap();
        if another {
            world.start(&carol, start(&bob.user)).unwrap();
        }
        let bob = world.replace_phone(bob, backup, &[&carol]);
        assert_eq!(bob.state(&chat), Some(ChatState::Incoming), "as in the backup");
        bob.network.take_calls();
        world.sync(&bob);
        assert_eq!(bob.state(&chat), None);
        assert_eq!(bob.chats().len(), usize::from(another));
        assert!(
            !bob.network.take_calls().contains(&Call::Leave),
            "Alice sees nothing of it"
        );
    }
}

#[test]
fn a_chat_that_was_left_meanwhile_is_over_and_keeps_its_messages() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&bob, &alice]);
    let backup = bob.disk.copy();
    world.delete(&bob, &chat).unwrap();
    let mut bob = world.replace_phone(bob, backup, &[&alice]);
    assert_eq!(bob.state(&chat), Some(ChatState::Active), "as in the backup");
    // It is not over before the first sync, however often the app opens, nor
    // while the phone cannot tell.
    world.restart(&mut bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    bob.network.set_unreadable(true);
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    bob.network.set_unreadable(false);
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    world.delete(&bob, &chat).unwrap();
    assert_eq!(bob.chats(), []);
    assert_eq!(world.kept(&bob, "leaving/"), Vec::<String>::new());
}

#[test]
fn an_invitation_that_was_withdrawn_meanwhile_is_forgotten() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let room = world.invite(&alice, &bob.user);
    world.sync(&bob);
    assert_eq!(world.kept(&bob, "invite/").len(), 1);
    let backup = bob.disk.copy();
    let (client, peer) = (alice.clone(), bob.user.clone());
    world.call(async move { client.kick(&room, &peer, None).await.unwrap() });
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    assert_eq!(world.kept(&bob, "invite/"), Vec::<String>::new());
}

#[test]
fn a_replaced_request_that_was_withdrawn_meanwhile_is_forgotten() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let [first, second] = [(); 2].map(|()| {
        let room = world.invite(&alice, &bob.user);
        world.send_request(&alice, &bob.user, &room, "Hello");
        world.sync(&bob);
        room
    });
    assert_eq!(bob.chats().len(), 1);
    assert_eq!(world.kept(&bob, "leaving/"), [format!("leaving/{first}")]);
    let backup = bob.disk.copy();
    let peer = bob.user.clone();
    world.call(async move { alice.kick(&first, &peer, None).await.unwrap() });
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    assert_eq!(world.kept(&bob, "leaving/"), Vec::<String>::new());
    let [chat] = &bob.chats()[..] else {
        panic!("the newer request is there still");
    };
    assert_eq!(room_of(&chat.id), second);
}

#[test]
fn a_chat_that_the_user_deletes_before_the_first_sync_is_left_after_it() {
    for restarts in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let backup = bob.disk.copy();
        let mut bob = world.replace_phone(bob, backup, &[]);
        world.delete(&bob, &chat).unwrap();
        assert_eq!(bob.chats(), []);
        let left = |world: &mut World, chat: &ConversationId| {
            world.sync(&alice);
            alice.state(chat) == Some(ChatState::PeerLeft)
        };
        if restarts {
            world.restart(&mut bob);
        }
        assert!(!left(&mut world, &chat), "the phone does not know the room yet");
        assert_eq!(world.kept(&bob, "leaving/").len(), 1);
        world.sync(&bob);
        assert!(left(&mut world, &chat));
        assert_eq!(world.kept(&bob, "leaving/"), Vec::<String>::new());
    }
}
