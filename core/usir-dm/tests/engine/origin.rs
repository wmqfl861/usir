// SPDX-License-Identifier: AGPL-3.0-only

//! Servers that pass off a room of something else as a direct chat.

use std::sync::Arc;
use std::time::Duration;

use usir_dm::engine::ChatState;
use usir_dm::view;
use usir_testkit::matrix::FakeMatrixClient;
use usir_types::archive::ConversationKind;
use usir_types::matrix::{CreateRoom, KeyRule, MatrixGateway, Membership, SyncItem};
use usir_types::{Archive, ConversationId, ErrorKind, RoomId, UserId};

use crate::network::Call;
use crate::world::{Phone, World, room_of, start};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A channel that `service` creates and `members` are in.
fn channel(world: &mut World, service: &Arc<FakeMatrixClient>, members: &[&Phone]) -> RoomId {
    let request = CreateRoom {
        encrypted: true,
        invite: members.iter().map(|phone| phone.user.clone()).collect(),
        ..CreateRoom::default()
    };
    let (creator, clients) = (service.clone(), members.iter().map(|phone| phone.client()));
    let clients: Vec<_> = clients.collect();
    world.call(async move {
        let room = creator.create_room(request).await.unwrap();
        for client in clients {
            client.join(&room).await.unwrap();
        }
        room
    })
}

/// What the community module of the app does with the channels it knows.
/// The room stands for the space of its community as well.
fn use_as_channel(world: &mut World, phone: &Phone, room: &RoomId) -> KeyRule {
    let (client, room) = (phone.client(), room.clone());
    let rule = KeyRule::Community { space: room.clone() };
    let set = rule.clone();
    world.call(async move {
        client.sync_once(Duration::ZERO).await.unwrap();
        client.set_key_rule(&room, set).await.unwrap();
    });
    rule
}

fn membership(world: &mut World, phone: &Phone, room: &RoomId) -> Option<Membership> {
    let (client, room, user) = (phone.client(), room.clone(), phone.user.clone());
    let members = world.call(async move { client.members(&room).await.unwrap() });
    members.into_iter().find(|m| m.user_id == user).map(|m| m.membership)
}

/// The server shows `phone` an invitation to `room` from `inviter`.
fn made_up_invitation(world: &mut World, phone: &Phone, room: &RoomId, inviter: &UserId) {
    phone.network.make_up(&SyncItem::Invited {
        room_id: room.clone(),
        inviter: Some(inviter.clone()),
    });
    world.run();
}

#[test]
fn a_channel_of_a_community_is_no_direct_chat() {
    let mut world = World::new();
    let (bob, carol) = (world.phone("bob"), world.phone("carol"));
    let (service, alice) = (world.device("service"), world.device("alice"));
    let alice_id = alice.session().unwrap().user_id;
    let service_id = service.session().unwrap().user_id;
    // Bob is in all three channels. His community module has seen only the
    // second one yet.
    let (new, used) = (
        channel(&mut world, &service, &[&bob]),
        channel(&mut world, &service, &[&bob]),
    );
    let shared = channel(&mut world, &service, &[&bob, &carol]);
    let rule = use_as_channel(&mut world, &bob, &used);

    // Alice did not create the channels. The account that did may be the
    // server's own.
    for (from, room, inviter) in [
        (&alice, &new, &alice_id),
        (&alice, &used, &alice_id),
        (&service, &used, &service_id),
        (&service, &shared, &service_id),
    ] {
        world.send_request(from, &bob.user, room, "Hello");
        world.sync(&bob);
        made_up_invitation(&mut world, &bob, room, inviter);
        world.pass(DAY);
        assert_eq!(bob.chats(), []);
        assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
        assert_eq!(membership(&mut world, &bob, room), Some(Membership::Join));
    }
    assert_eq!(bob.client().key_rule(&used), Some(rule));
    assert_eq!(bob.client().key_rule(&new), None);
    assert_eq!(bob.client().key_rule(&shared), None);
}

#[test]
fn a_room_that_somebody_else_created_is_no_direct_chat() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let (alice, carol) = (world.device("alice"), world.device("carol"));
    let alice_id = alice.session().unwrap().user_id;
    // It looks like a direct chat, and Alice may invite others to it.
    let room = world.invite(&carol, &alice_id);
    let (joins, target, to) = (alice.clone(), room.clone(), bob.user.clone());
    world.call(async move {
        joins.join(&target).await.unwrap();
        joins.invite(&target, &to).await.unwrap();
    });
    world.send_request(&alice, &bob.user, &room, "Hello");
    world.sync(&bob);
    world.pass(DAY);
    assert_eq!(bob.chats(), []);
    assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
}

#[test]
fn a_new_chat_takes_no_room_that_was_there_before() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let service = world.device("service");
    let chat = world.chat(&alice, &bob);
    let before = alice.chats();
    let general = channel(&mut world, &service, &[&alice]);
    world.sync(&alice);

    for room in [room_of(&chat), general] {
        alice.network.give_room(room.clone());
        let error = world.start(&alice, start(&carol.user)).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Internal);
        assert_eq!(alice.chats(), before);
        assert_eq!(membership(&mut world, &alice, &room), Some(Membership::Join));
    }
    // The user can try again.
    world.start(&alice, start(&carol.user)).unwrap();
    world.sync(&carol);
    assert_eq!(carol.chats().len(), 1);
}

#[test]
fn a_chat_stays_when_the_server_says_its_room_is_a_channel() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    // The key rules are gone when the app starts, and the community module
    // is first to set one. It cannot do that for a room that the account is
    // only invited to.
    world.close(&mut bob);
    use_as_channel(&mut world, &bob, &room_of(&chat));
    world.open(&mut bob);
    let direct = Some(KeyRule::Direct {
        peer: alice.user.clone(),
        master_key: world.master_key(&alice.user),
    });
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    assert_eq!(bob.client().key_rule(&room_of(&chat)), direct);
}

/// Whoever reads a message while the app is not open goes by the archive.
#[test]
fn the_archive_says_which_rule_a_chat_has() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let agree = |world: &mut World, chat: &ConversationId, phones: [&Phone; 2]| {
        phones.map(|phone| {
            let (disk, id) = (phone.disk.clone(), chat.clone());
            let kept = world.call(async move { view::read_key_rule(&*disk, &id).await.unwrap() });
            assert_eq!(kept, phone.client().key_rule(&room_of(chat)));
            kept.is_some()
        })
    };
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    assert_eq!(agree(&mut world, &chat, [&alice, &bob]), [false, false]);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    assert_eq!(agree(&mut world, &chat, [&alice, &bob]), [true, false]);
    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(agree(&mut world, &chat, [&alice, &bob]), [true, true]);
}

#[test]
fn a_chat_stays_when_the_server_shows_another_creator_of_its_room() {
    let mut world = World::new();
    let (mut alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    let somebody = UserId::new("@somebody:hs1.usir.test");
    for phone in [&mut alice, &mut bob] {
        world.close(phone);
        phone.network.show_creator(somebody.clone());
        world.open(phone);
        assert_eq!(phone.state(&chat), Some(ChatState::Active));
        let rule = phone.client().key_rule(&room_of(&chat));
        assert!(matches!(rule, Some(KeyRule::Direct { .. })), "{rule:?}");
    }
}

#[test]
fn a_new_chat_goes_when_its_room_turns_out_to_be_another_ones() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let service = world.device("service");
    let general = channel(&mut world, &service, &[]);
    alice.network.give_room(general.clone());
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    assert_eq!(alice.client().key_rule(&general), None);

    // With the next sync comes who created it.
    let (creator, room, member) = (service.clone(), general.clone(), alice.user.clone());
    world.call(async move { creator.invite(&room, &member).await.unwrap() });
    world.sync(&alice);
    assert_eq!(alice.chats(), []);
    assert_eq!(alice.client().key_rule(&general), None);
    world.pass(DAY);
    assert!(!alice.network.take_calls().contains(&Call::Leave));
}

#[test]
fn the_archive_has_a_chat_before_its_room_has_a_key_rule() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let saved = |world: &mut World, phone: &Phone| {
        let (disk, chat) = (phone.disk.clone(), chat.clone());
        let record = world.call(async move { disk.conversation(&chat).await.unwrap() });
        record.map(|record| (record.kind, record.room_id))
    };
    let direct = Some((ConversationKind::Direct, Some(room_of(&chat))));
    assert_eq!(saved(&mut world, &alice), direct);

    // Nothing can be saved: no rule either.
    let gate = bob.network.hold_answer(Call::Join);
    let accepting = world.begin(bob.accepting(&chat));
    bob.disk.set_full(true);
    gate.open();
    world.run();
    world.sync(&bob);
    assert_eq!(accepting.answer().unwrap().unwrap_err().kind, ErrorKind::Internal);
    assert_eq!(bob.client().key_rule(&room_of(&chat)), None);
    bob.disk.set_full(false);
    world.pass(DAY);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    assert!(bob.client().key_rule(&room_of(&chat)).is_some());
}
