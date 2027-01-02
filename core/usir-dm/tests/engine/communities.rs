// SPDX-License-Identifier: AGPL-3.0-only

//! Requests through the member list of a community: they name it only when
//! both accounts are in it, and a user who does not want any does not see
//! them.

use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use usir_dm::engine::{COMMUNITY_REQUESTS, ChatState, HIDE_IP, StartChat};
use usir_dm::events::{REQUEST, Request};
use usir_testkit::matrix::FakeMatrixClient;
use usir_types::error::codes;
use usir_types::matrix::{CreateRoom, MatrixGateway, RoomProfile, StateEvent};
use usir_types::{CommunityRef, ConversationId, ErrorKind, RoomId, UserId, UsirError};

use crate::network::{Call, Fault, Gate};
use crate::world::{Phone, World, start};

const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The account of a server that creates its communities.
pub struct Service(Arc<FakeMatrixClient>);

impl Service {
    pub fn new(world: &mut World) -> Self {
        Self(world.device("usir-service"))
    }

    pub fn community(&self, world: &mut World, members: &[&Phone]) -> CommunityRef {
        self.room(world, "m.space", members)
    }

    /// A room that anybody may join, created as a `room_type`.
    fn room(&self, world: &mut World, room_type: &str, members: &[&Phone]) -> CommunityRef {
        let creation = json!({ "type": room_type });
        let request = CreateRoom {
            encrypted: false,
            initial_state: vec![StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }))],
            creation_content: creation.as_object().unwrap().clone(),
            ..CreateRoom::default()
        };
        let service = self.0.clone();
        let community = CommunityRef {
            server_name: "hs1.usir.test".to_owned(),
            space_id: world.call(async move { service.create_room(request).await.unwrap() }),
        };
        for member in members {
            join(world, member, &community);
        }
        world.sync_all(members);
        community
    }
}

fn join(world: &mut World, phone: &Phone, community: &CommunityRef) {
    let (client, community) = (phone.client(), community.clone());
    let via = [community.server_name];
    world.call(async move { client.join_via(&community.space_id, &via).await.unwrap() });
}

fn leave(world: &mut World, phone: &Phone, community: &CommunityRef) {
    let (client, space) = (phone.client(), community.space_id.clone());
    world.call(async move { client.leave(&space).await.unwrap() });
}

/// `from` asks `to`, whom it found in `community`.
pub fn ask(world: &mut World, from: &Phone, to: &Phone, community: &CommunityRef) -> ConversationId {
    let request = StartChat {
        source: Some(community.clone()),
        ..start(&to.user)
    };
    let chat = world.start(from, request).unwrap();
    world.sync_all(&[from, to]);
    chat
}

/// The community that the request of a chat names.
fn named(phone: &Phone, chat: &ConversationId) -> Option<CommunityRef> {
    let view = phone.view(chat).expect("the request shows");
    view.request.expect("it waits").source
}

/// How often `phone` asked the server for an account since the last time, or
/// since its app opened.
fn checks(phone: &Phone) -> usize {
    let calls = phone.network.take_calls();
    calls.into_iter().filter(|call| *call == Call::CheckContact).count()
}

fn down() -> UsirError {
    UsirError::network("the server is down")
}

/// The chats that `phone` showed since the last time, even if only for a
/// moment.
fn showed(phone: &Phone) -> Vec<ConversationId> {
    phone.disk.take_let_through().into_keys().collect()
}

#[test]
fn a_request_names_the_community_that_both_are_in() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);

    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    assert_eq!(named(&bob, &chat), Some(club.clone()));
    world.restart(&mut bob);
    assert_eq!(named(&bob, &chat), Some(club.clone()));
    // What was true when it came stays, as the user may answer later.
    leave(&mut world, &alice, &club);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(named(&bob, &chat), Some(club));

    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

#[test]
fn a_request_shows_the_name_that_its_sender_has_in_the_community() {
    let mut world = World::new();
    let (alice, mut bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let service = Service::new(&mut world);
    let club = service.community(&mut world, &[&alice, &bob, &carol]);
    let hers = service.community(&mut world, &[&carol]);
    for (member, community, name) in [
        (&alice, &club, "Ali"),
        (&carol, &club, "Carol"),
        (&carol, &hers, "Queen"),
    ] {
        let (client, space) = (member.client(), community.space_id.clone());
        let profile = RoomProfile {
            displayname: Some(name.to_owned()),
            avatar_url: None,
        };
        world.call(async move { client.set_own_room_profile(&space, &profile).await.unwrap() });
    }
    world.sync_all(&[&alice, &bob, &carol]);

    let from_alice = ask(&mut world, &alice, &bob, &club);
    let from_carol = ask(&mut world, &carol, &bob, &hers);
    for restarted in [false, true] {
        if restarted {
            world.restart(&mut bob);
        }
        let name = |chat| bob.view(chat).unwrap().name;
        assert_eq!(name(&from_alice).as_deref(), Some("Ali"), "{restarted}");
        assert_eq!(name(&from_carol), None, "he is not in that one: {restarted}");
    }
}

#[test]
fn a_request_does_not_name_what_is_not_true() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let service = Service::new(&mut world);
    let both = [&alice, &bob];
    let club = service.community(&mut world, &both);
    let hers = service.community(&mut world, &[&alice]);
    let his = service.community(&mut world, &[&bob]);
    let she_left = service.community(&mut world, &both);
    leave(&mut world, &alice, &she_left);
    let he_left = service.community(&mut world, &both);
    leave(&mut world, &bob, &he_left);
    let no_space = service.room(&mut world, "m.other", &both);
    let shown_wrong = service.community(&mut world, &both);
    let creation = json!({ "type": "m.space", "room_version": "12" });
    let shown = world
        .server
        .show_creation(&shown_wrong.space_id, &UserId::new("@another:hs1.usir.test"), creation);
    shown.unwrap();
    world.sync_all(&both);

    let elsewhere = CommunityRef {
        server_name: "hs2.usir.test".to_owned(),
        ..club.clone()
    };
    let unheard_of = CommunityRef {
        space_id: RoomId::new("!space"),
        ..club.clone()
    };
    for claimed in [
        hers,
        his,
        she_left,
        he_left,
        no_space,
        shown_wrong,
        elsewhere,
        unheard_of,
    ] {
        let chat = ask(&mut world, &alice, &bob, &claimed);
        assert_eq!(named(&bob, &chat), None, "{claimed:?}");
        assert_eq!(named(&alice, &chat), Some(claimed), "her own app keeps it");
        world.decline(&bob, &chat).unwrap();
        world.delete(&alice, &chat).unwrap();
        world.sync_all(&both);
    }
    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(named(&bob, &chat), Some(club));
}

/// Nor does it when the request named a true one first, and another one while
/// the phone looked.
#[test]
fn what_was_true_of_one_community_says_nothing_of_another() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let service = Service::new(&mut world);
    let club = service.community(&mut world, &[&alice, &bob]);
    let his = service.community(&mut world, &[&bob]);
    let gate = bob.network.hold_answer(Call::CheckContact);
    let chat = ask(&mut world, &alice, &bob, &club);
    let again = json!({ "v": 1, "room_id": chat.room_of_direct_chat().unwrap(), "source": his });
    world.send_to_devices(&alice.client(), &bob.user, REQUEST, again);
    world.sync(&bob);
    gate.open();
    world.run();
    world.pass(MINUTE);
    assert_eq!(named(&bob, &chat), None);
}

#[test]
fn a_list_that_anyone_can_read_does_not_make_this_account_a_member() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
    leave(&mut world, &bob, &club);
    world.sync(&bob);
    bob.network.publish_lists();
    let (network, space) = (bob.network.clone(), club.space_id.clone());
    let list = world.call(async move { network.complete_members(&space).await.unwrap() });
    assert!(list.iter().any(|member| member.user_id == alice.user));
    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(named(&bob, &chat), None);

    // Nor when it leaves while the phone looks.
    let carol = world.phone("carol");
    join(&mut world, &bob, &club);
    join(&mut world, &carol, &club);
    world.sync_all(&[&bob, &carol]);
    let gate = bob.network.hold(Call::CompleteMembers);
    let chat = ask(&mut world, &carol, &bob, &club);
    leave(&mut world, &bob, &club);
    gate.open();
    world.run();
    assert_eq!(named(&bob, &chat), None);
}

#[test]
fn a_user_who_wants_none_does_not_see_them_and_the_other_is_declined() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob, &carol]);
    // One that is there already stays.
    let earlier = ask(&mut world, &carol, &bob, &club);
    world.set_default(&bob, COMMUNITY_REQUESTS, false);
    assert_eq!(named(&bob, &earlier), Some(club.clone()));
    showed(&bob);

    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(alice.state(&chat), Some(ChatState::Declined));
    assert_eq!(showed(&bob), from_ref(&earlier));
    for prefix in ["invite/", "request/", "leaving/"] {
        assert_eq!(world.kept(&bob, prefix), Vec::<String>::new(), "{prefix}");
    }

    // By link or QR code, or so it says.
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    let chat = world.request(&alice, &bob);
    assert_eq!(named(&bob, &chat), None);
    world.decline(&bob, &chat).unwrap();
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);

    world.set_default(&bob, COMMUNITY_REQUESTS, true);
    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(named(&bob, &chat), Some(club));
}

/// Anybody can name a community. Declined, they would see when this phone is
/// online.
#[test]
fn whoever_is_not_in_the_community_gets_no_answer() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let service = Service::new(&mut world);
    let club = service.community(&mut world, &[&bob]);
    world.set_default(&bob, COMMUNITY_REQUESTS, false);

    let chat = ask(&mut world, &alice, &bob, &club);
    let mut looks = checks(&bob);
    for _ in 0..8 {
        world.pass(DAY);
        looks += checks(&bob);
        world.restart(&mut bob);
        world.sync_all(&[&alice, &bob]);
        looks += checks(&bob);
    }
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    assert_eq!(showed(&bob), []);
    assert_eq!(looks, 7, "it looks a few times, as it could have come too early");
    assert_eq!(world.kept(&bob, "request/"), Vec::<String>::new(), "and forgets it");
}

/// The news that the sender joined can take longer than its request.
#[test]
fn a_member_who_seems_to_be_none_at_first_is_declined_later() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let club = Service::new(&mut world).community(&mut world, &[&bob]);
    world.set_default(&bob, COMMUNITY_REQUESTS, false);
    let chat = ask(&mut world, &alice, &bob, &club);
    join(&mut world, &alice, &club);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Declined));
    assert_eq!(showed(&bob), []);
}

#[test]
fn an_account_is_declined_once_a_day() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
    world.set_default(&bob, COMMUNITY_REQUESTS, false);
    let again = |world: &mut World, bob: &Phone, chat: &ConversationId| {
        world.delete(&alice, chat).unwrap();
        world.sync_all(&[&alice, bob]);
        ask(world, &alice, bob, &club)
    };

    let mut chat = ask(&mut world, &alice, &bob, &club);
    for _ in 0..3 {
        assert_eq!(alice.state(&chat), Some(ChatState::Declined));
        chat = again(&mut world, &bob, &chat);
        checks(&bob);
        world.pass(DAY - MINUTE);
        let looks = checks(&bob);
        world.restart(&mut bob);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(alice.state(&chat), Some(ChatState::Requested));
        assert_eq!(looks + checks(&bob), 0, "nor does this phone look it up before");
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
    }
    assert_eq!(alice.state(&chat), Some(ChatState::Declined));
    assert_eq!(showed(&bob), []);

    // Later nothing is left of it.
    assert_eq!(world.kept(&bob, "declined/"), [format!("declined/{}", alice.user)]);
    world.pass(DAY);
    world.sync(&bob);
    assert_eq!(world.kept(&bob, "declined/"), Vec::<String>::new());
}

#[test]
fn few_accounts_are_declined_a_day() {
    for at_once in [false, true] {
        few_are_declined(at_once);
    }
}

/// With `at_once` the phone checks several requests at the same time.
fn few_are_declined(at_once: bool) {
    let mut world = World::new();
    let mut bob = world.phone("bob");
    let others: Vec<_> = (0..12).map(|number| world.phone(&format!("member{number}"))).collect();
    let everybody: Vec<_> = others.iter().chain([&bob]).collect();
    let club = Service::new(&mut world).community(&mut world, &everybody);
    world.set_default(&bob, COMMUNITY_REQUESTS, false);
    world.set_online(&bob, false);
    let chats: Vec<_> = others.iter().map(|other| ask(&mut world, other, &bob, &club)).collect();
    let hold = |_| bob.network.hold_answer(Call::CompleteMembers);
    let gates: Vec<_> = others.iter().filter(|_| at_once).map(hold).collect();
    world.set_online(&bob, true);
    world.sync(&bob);
    gates.iter().for_each(Gate::open);
    world.run();

    let declined = |world: &mut World, bob: &Phone| {
        world.sync_all(&others.iter().chain([bob]).collect::<Vec<_>>());
        let states = others.iter().zip(&chats).map(|(other, chat)| other.state(chat));
        states.filter(|state| *state == Some(ChatState::Declined)).count()
    };
    assert_eq!(declined(&mut world, &bob), 10);
    checks(&bob);
    world.pass(DAY - MINUTE);
    let looks = checks(&bob);
    world.restart(&mut bob);
    assert_eq!(declined(&mut world, &bob), 10);
    assert_eq!(looks + checks(&bob), 0);
    world.pass(MINUTE);
    assert_eq!(declined(&mut world, &bob), 12);
    assert_eq!(showed(&bob), []);
}

#[test]
fn what_was_not_declined_yet_shows_when_the_user_wants_them_again() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let (carol, dave, erin) = (world.phone("carol"), world.phone("dave"), world.phone("erin"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
    world.set_default(&bob, COMMUNITY_REQUESTS, false);
    // One waits for its turn, one is from an account that is not a member,
    // which this phone does not look up any more, of one there is only a
    // half, and one names no community and waits for its next check.
    let first = ask(&mut world, &alice, &bob, &club);
    world.delete(&alice, &first).unwrap();
    world.sync_all(&[&alice, &bob]);
    let of_carol = ask(&mut world, &carol, &bob, &club);
    world.pass(DAY * 5);
    let of_alice = ask(&mut world, &alice, &bob, &club);
    world.delete(&alice, &of_alice).unwrap();
    world.sync_all(&[&alice, &bob]);
    let of_alice = ask(&mut world, &alice, &bob, &club);
    let half = Request {
        room_id: RoomId::new("!elsewhere"),
        note: None,
        source: Some(club.clone()),
        policy: None,
    };
    world.send_to_devices(&dave.client(), &bob.user, REQUEST, half.to_content());
    bob.network.fault(Call::CheckContact, Fault::Refused(down()));
    world.start(&erin, start(&bob.user)).unwrap();
    world.sync_all(&[&alice, &bob, &carol]);
    assert_eq!(bob.chats(), []);
    checks(&bob);

    world.set_default(&bob, COMMUNITY_REQUESTS, true);
    assert_eq!(checks(&bob), 2);
    assert_eq!(named(&bob, &of_alice), Some(club));
    assert_eq!(named(&bob, &of_carol), None);
    assert_eq!(bob.chats().len(), 2);
}

/// The setting counts as it is when the check is over.
#[test]
fn the_user_changes_it_while_a_request_is_checked() {
    for wanted in [false, true] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
        world.set_default(&bob, COMMUNITY_REQUESTS, !wanted);
        let answer = bob.network.hold_answer(Call::CompleteMembers);
        let chat = ask(&mut world, &alice, &bob, &club);
        assert_eq!(bob.chats(), []);
        world.set_default(&bob, COMMUNITY_REQUESTS, wanted);
        answer.open();
        world.sync_all(&[&alice, &bob]);
        let state = if wanted {
            ChatState::Requested
        } else {
            ChatState::Declined
        };
        assert_eq!(alice.state(&chat), Some(state));
        assert_eq!(bob.state(&chat), wanted.then_some(ChatState::Incoming));
    }
}

#[test]
fn nothing_shows_while_the_settings_cannot_be_read() {
    for wanted in [false, true] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
        let answer = bob.network.hold_answer(Call::CompleteMembers);
        let chat = ask(&mut world, &alice, &bob, &club);
        bob.disk.lose_settings(true);
        world.set_default(&bob, COMMUNITY_REQUESTS, wanted);
        answer.open();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(bob.chats(), []);
        assert_eq!(alice.state(&chat), Some(ChatState::Requested), "nor is it declined");
        bob.disk.lose_settings(false);
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
        let state = if wanted {
            ChatState::Requested
        } else {
            ChatState::Declined
        };
        assert_eq!(alice.state(&chat), Some(state));
        assert_eq!(showed(&bob), Vec::from_iter(wanted.then_some(chat)));
    }
}

#[test]
fn a_setting_that_says_neither_counts_as_unset() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
    world.set_default(&bob, COMMUNITY_REQUESTS, "sometimes");
    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(named(&bob, &chat), Some(club));
}

/// As for every other request.
#[test]
fn a_check_that_failed_waits_for_its_time() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
    bob.network.fault(Call::CheckContact, Fault::Refused(down()));
    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(checks(&bob), 1);
    world.restart(&mut bob);
    world.set_default(&bob, HIDE_IP, true);
    assert_eq!(checks(&bob), 0);
    world.pass(MINUTE);
    assert_eq!(named(&bob, &chat), Some(club));
}

#[test]
fn a_lookup_that_fails_is_done_again_and_one_that_is_refused_says_no() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
    bob.network.fault(Call::CompleteMembers, Fault::Refused(down()));
    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(bob.chats(), [], "it could name the community in a moment");
    world.pass(MINUTE);
    assert_eq!(named(&bob, &chat), Some(club.clone()));
    world.decline(&bob, &chat).unwrap();
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);

    let refused = UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, "not for you");
    bob.network.fault(Call::CompleteMembers, Fault::Refused(refused));
    let chat = ask(&mut world, &alice, &bob, &club);
    assert_eq!(named(&bob, &chat), None);
}
