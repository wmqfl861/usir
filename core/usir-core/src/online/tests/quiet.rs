// SPDX-License-Identifier: AGPL-3.0-only

//! What the user does not want to hear of.

use std::collections::BTreeSet;
use std::slice;

use usir_community::Change;
use usir_testkit::clock::PhoneClock;
use usir_types::matrix::StateEvent;
use usir_types::push::PushRuleKind;
use usir_types::{Archive, CommunityRef, ConversationId, ErrorKind, JoinMode, MatrixGateway, RoomId, error};

use super::modules::{SECOND, TENTH, in_time, start_chat, takes};
use super::settings::Shown;
use super::*;
use crate::test_phone::BOB;

/// The push rule that keeps quiet about `room`, as every phone of the account
/// has to know it.
fn rule(room: &RoomId, quiet: Quiet) -> (PushRuleKind, String) {
    match quiet {
        Quiet::ButMentions => (PushRuleKind::Room, room.to_string()),
        Quiet::All => (PushRuleKind::Override, format!("org.usir.muted.{room}")),
    }
}

impl App {
    /// Follows what the user does not want to hear of in `room`.
    fn quiet(&self, room: &RoomId) -> Shown<Option<Quiet>> {
        let (rooms, room) = (self.online.quiet_rooms(), room.clone());
        Shown::of(rooms.map(move |rooms| rooms.of(&room)))
    }

    /// Until the server has a push rule for each of `rooms`, and for no other,
    /// and this phone knows that it has.
    async fn has_told(&self, world: &World, rooms: &[RoomId], quiet: Quiet) {
        let (server, user) = (world.server.matrix(), self.user());
        let expected: BTreeSet<_> = rooms.iter().map(|room| rule(room, quiet).1).collect();
        let archive = self.modules().await.archive;
        in_time(world, async || {
            let rules = server.push_rules_of(&user).into_iter();
            let ours = rules.filter(|rule| rule.actions.is_empty());
            let are_all = ours.map(|rule| rule.id).collect::<BTreeSet<_>>() == expected;
            let kept = archive.records("notices", "quiet/").await.unwrap();
            let waits = |entry: &[u8]| String::from_utf8_lossy(entry).contains("by");
            are_all && kept.len() == expected.len() && !kept.iter().any(|(_, entry)| waits(entry))
        })
        .await;
    }

    /// The space and the channels of `community`, once there are `count` of
    /// them.
    async fn rooms_of(&self, world: &World, community: &CommunityRef, count: usize) -> Vec<RoomId> {
        let communities = self.modules().await.communities;
        let rooms = async || {
            let view = communities.engine().await.view(&community.space_id)?;
            let channels: Vec<_> = view.channels.into_iter().filter_map(|channel| channel.room).collect();
            (channels.len() == count).then_some(channels)
        };
        in_time(world, async || rooms().await.is_some()).await;
        let space = community.space_id.clone();
        rooms().await.unwrap().into_iter().chain([space]).collect()
    }

    async fn joins(&self, world: &World, community: &CommunityRef) -> Vec<RoomId> {
        let joined = self.online.with(|modules| async move {
            let updates = modules.communities.engine().await.join(community.clone()).await?;
            modules.communities.tell(updates);
            Ok(())
        });
        joined.await.unwrap();
        self.rooms_of(world, community, 3).await
    }

    async fn change(&self, world: &World, space: &RoomId, change: Change) {
        let change = self
            .online
            .with(|modules| async move { modules.communities.engine().await.change(space, change).await });
        let (changed, _) = takes(world, TENTH, change).await;
        changed.unwrap();
    }
}

/// The server of the community `space` has made the room of the channel `key`.
async fn make_channel(world: &World, space: &RoomId, key: &str) {
    const STATUS: &str = "org.usir.community.status";
    let service = world.server.matrix().logged_in_client("usir-service").await;
    let mut status = service.state(space, STATUS, "").await.unwrap().unwrap();
    status["channels"][key] = json!("!new:fake.usir.test");
    let status = StateEvent::new(STATUS, status);
    service.send_state(space, status).await.unwrap();
}

fn room_of(chat: &ConversationId) -> RoomId {
    chat.room_of_direct_chat().unwrap()
}

#[tokio::test]
async fn a_muted_chat_makes_no_sound() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    let room = room_of(&chat);
    let quiet = bob.quiet(&room);
    quiet.is(None).await;
    bob.online.mute_chat(&chat, true).await.unwrap();
    quiet.is(Some(Quiet::All)).await;
    bob.has_told(&world, slice::from_ref(&room), Quiet::All).await;

    // Nothing of it is on the icon.
    alice.send(&chat, "one").await;
    let archive = bob.modules().await.archive;
    in_time(&world, async || archive.total_unread().await.unwrap() == 1).await;
    let badges = Shown::of(bob.online.unread());
    badges.is(0).await;
    bob.online.mute_chat(&chat, false).await.unwrap();
    quiet.is(None).await;
    badges.is(1).await;
    bob.has_told(&world, &[], Quiet::All).await;

    // It is deleted, and with it what the server knows of it.
    bob.online.mute_chat(&chat, true).await.unwrap();
    bob.has_told(&world, &[room], Quiet::All).await;
    let delete = bob.online.with(|modules| {
        let chat = chat.clone();
        async move { modules.chats.delete(&chat).await }
    });
    delete.await.unwrap();
    bob.has_told(&world, &[], Quiet::All).await;
    quiet.is(None).await;
    for is_muted in [true, false] {
        let gone = bob.online.mute_chat(&chat, is_muted).await.unwrap_err();
        assert_eq!(gone.kind, ErrorKind::NotFound);
    }
}

/// It counts without a network as well, and the server gets it later. What it
/// has already it does not get again.
#[tokio::test]
async fn the_server_hears_of_it_when_it_is_there() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let (server, user) = (world.server.matrix(), bob.user());
    let chat = start_chat(&alice, &bob).await;
    let room = room_of(&chat);
    let rules = || server.push_rules_of(&user).len();
    let before = rules();

    world.server.set_reachable(false);
    bob.host.set_network(NetworkState::Cellular);
    bob.shows(Connection::ServerUnreachable).await;
    bob.online.mute_chat(&chat, true).await.unwrap();
    let phone = bob.close().await;
    let bob = App::open(&world, phone).await;
    bob.quiet(&room).is(Some(Quiet::All)).await;
    bob.shows(Connection::ServerUnreachable).await;
    assert_eq!(rules(), before);
    world.server.set_reachable(true);
    bob.host.set_network(NetworkState::Wifi);
    bob.has_told(&world, slice::from_ref(&room), Quiet::All).await;

    // The server has it, and cannot say so before the app is closed.
    world.server.lose_answer_after(0);
    bob.online.mute_chat(&chat, false).await.unwrap();
    eventually(|| rules() == before).await;
    bob.online.mute_chat(&chat, true).await.unwrap();
    bob.has_told(&world, slice::from_ref(&room), Quiet::All).await;

    let changes = server.push_rule_changes_of(&user);
    let phone = bob.close().await;
    let bob = App::open(&world, phone).await;
    bob.shows(Connection::Connected).await;
    let quiet = bob.quiet(&room);
    let ((), _) = takes(&world, SECOND, world.clock.sleep(Duration::from_secs(120))).await;
    quiet.is(Some(Quiet::All)).await;
    assert_eq!(server.push_rule_changes_of(&user), changes);
}

/// The user has set the clock a day ahead, and sets it right, as the app
/// tells them to, while the server does not know yet.
#[tokio::test]
async fn a_clock_that_is_set_right_does_not_keep_it_from_the_server() {
    let world = World::new();
    let clock = PhoneClock::new(Arc::new(world.clock.clone()));
    clock.set_ahead(24 * 60);
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up_with(Arc::new(clock.clone()), &world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    world.server.set_reachable(false);
    bob.host.set_network(NetworkState::Cellular);
    bob.shows(Connection::ServerUnreachable).await;
    bob.online.mute_chat(&chat, true).await.unwrap();
    takes(&world, SECOND, world.clock.sleep(Duration::from_secs(30))).await;

    clock.set_ahead(0);
    world.server.set_reachable(true);
    bob.host.set_network(NetworkState::Wifi);
    bob.has_told(&world, &[room_of(&chat)], Quiet::All).await;
}

/// All channels are as quiet as their community, whenever they come.
#[tokio::test]
async fn a_muted_community_only_tells_of_mentions() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let community = app.create_community().await;
    let space = &community.space_id;
    let rooms = app.rooms_of(&world, &community, 3).await;
    let quiet = app.quiet(space);
    quiet.is(None).await;
    app.online.mute_community(space, true).await.unwrap();
    quiet.is(Some(Quiet::ButMentions)).await;
    app.has_told(&world, &rooms, Quiet::ButMentions).await;
    let there = |world: &World, rule: &(PushRuleKind, String)| {
        let rules = world.server.matrix().push_rules_of(&app.user());
        rules.iter().any(|there| (there.kind, &there.id) == (rule.0, &rule.1))
    };
    assert!(there(&world, &rule(space, Quiet::ButMentions)));

    let name = "新书".to_owned();
    app.change(&world, space, Change::AddChannel { name }).await;
    let engine = app.modules().await.communities.engine().await;
    let mut channels = engine.view(space).unwrap().channels.into_iter();
    let key = channels.find(|channel| channel.room.is_none()).unwrap().key;
    drop(engine);
    make_channel(&world, space, &key).await;
    let more = app.rooms_of(&world, &community, 4).await;
    app.has_told(&world, &more, Quiet::ButMentions).await;
    app.change(&world, space, Change::RemoveChannel { key }).await;
    app.has_told(&world, &rooms, Quiet::ButMentions).await;

    // Not of these either.
    let mentions = Shown::of(app.online.quiet_rooms().map({
        let space = space.clone();
        move |rooms| rooms.hears_of_mentions(&space)
    }));
    mentions.is(true).await;
    app.online.hear_of_mentions(space, false).await.unwrap();
    quiet.is(Some(Quiet::All)).await;
    mentions.is(false).await;
    app.has_told(&world, &rooms, Quiet::All).await;
    assert!(there(&world, &rule(space, Quiet::All)));

    // This phone remembers that for the next time.
    app.online.mute_community(space, false).await.unwrap();
    quiet.is(None).await;
    mentions.is(false).await;
    let (server, user) = (world.server.matrix(), app.user());
    in_time(&world, async || {
        server.push_rules_of(&user).iter().all(|rule| !rule.actions.is_empty())
    })
    .await;
    app.online.mute_community(space, true).await.unwrap();
    app.has_told(&world, &rooms, Quiet::All).await;
}

/// Its servers cannot see whom a message mentions.
#[tokio::test]
async fn nothing_comes_from_a_muted_encrypted_community() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let community = app.create_community_for(JoinMode::Invite).await;
    let space = &community.space_id;
    let rooms = app.rooms_of(&world, &community, 3).await;
    let refused = app.online.hear_of_mentions(space, true).await.unwrap_err();
    assert_eq!(refused.code, error::codes::UNSUPPORTED);
    app.online.mute_community(space, true).await.unwrap();
    app.has_told(&world, &rooms, Quiet::All).await;
    app.online.mute_community(space, false).await.unwrap();
    app.has_told(&world, &[], Quiet::All).await;
}

#[tokio::test]
async fn nothing_is_muted_where_the_user_is_not() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let community = alice.create_community().await;
    let space = &community.space_id;
    let forbidden = async |bob: &App| {
        for call in [
            bob.online.mute_community(space, true).await,
            bob.online.hear_of_mentions(space, false).await,
        ] {
            assert_eq!(call.unwrap_err().code, error::codes::M_FORBIDDEN);
        }
    };
    forbidden(&bob).await;
    let rooms = bob.joins(&world, &community).await;
    bob.online.mute_community(space, true).await.unwrap();
    bob.has_told(&world, &rooms, Quiet::ButMentions).await;

    let left = bob.online.with(|modules| async move {
        let updates = modules.communities.engine().await.leave(space).await?;
        modules.communities.tell(updates);
        Ok(())
    });
    left.await.unwrap();
    bob.has_told(&world, &[], Quiet::All).await;
    forbidden(&bob).await;

    // They are back, and somebody removes them while the app is closed.
    bob.joins(&world, &community).await;
    bob.quiet(space).is(None).await;
    bob.online.mute_community(space, true).await.unwrap();
    bob.has_told(&world, &rooms, Quiet::ButMentions).await;
    let user = bob.user();
    let phone = bob.close().await;
    let removed = alice
        .online
        .with(|modules| async move { modules.communities.engine().await.remove(space, &user, None).await });
    removed.await.unwrap();
    let bob = App::open(&world, phone).await;
    bob.has_told(&world, &[], Quiet::All).await;
}

/// The next phone of the account has it from the server, and what another
/// client of the account changes counts as well.
#[tokio::test]
async fn it_moves_on_with_the_account() {
    let world = World::new();
    let alice = App::set_up_with_password(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    let community = alice.create_community().await;
    let space = &community.space_id;
    let mut rooms = alice.rooms_of(&world, &community, 3).await;
    alice.online.mute_community(space, true).await.unwrap();
    alice.online.hear_of_mentions(space, false).await.unwrap();
    alice.online.mute_chat(&chat, true).await.unwrap();
    rooms.push(room_of(&chat));
    alice.has_told(&world, &rooms, Quiet::All).await;
    let changes = world.server.matrix().push_rule_changes_of(&alice.user());

    let next = App::open(&world, Phone::new(&world)).await;
    world.log_in(&next.account, ALICE).await.unwrap();
    next.account.complete_takeover().await.unwrap();
    for room in &rooms {
        next.quiet(room).is(Some(Quiet::All)).await;
    }
    next.has_told(&world, &rooms, Quiet::All).await;
    let user = next.user();
    assert_eq!(world.server.matrix().push_rule_changes_of(&user), changes);

    let (kind, id) = rule(&room_of(&chat), Quiet::All);
    assert!(world.server.matrix().switch_push_rule_off(&user, kind, &id));
    in_time(&world, async || {
        let mut now = next.online.quiet_rooms();
        now.next().await.unwrap().of(&room_of(&chat)).is_none()
    })
    .await;
    next.quiet(space).is(Some(Quiet::All)).await;
}

/// One choice after the other, while the server is slow to answer.
#[tokio::test]
async fn the_last_choice_counts() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    let quiet = bob.quiet(&room_of(&chat));
    for is_muted in [true, false, true, false, false, true] {
        world.server.lose_answer_after(u32::from(is_muted));
        bob.online.mute_chat(&chat, is_muted).await.unwrap();
        quiet.is(is_muted.then_some(Quiet::All)).await;
    }
    bob.has_told(&world, &[room_of(&chat)], Quiet::All).await;
    quiet.is(Some(Quiet::All)).await;
}
