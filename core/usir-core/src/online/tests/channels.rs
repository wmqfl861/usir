// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of a channel on the phones of its members.

use usir_community::KeptCommunities;
use usir_types::archive::Window;
use usir_types::matrix::{KeyRule, RoomEvent};
use usir_types::{Archive, ConversationId, JoinMode, RoomId};

use super::modules::in_time;
use super::*;
use crate::channels::KeptChannel;
use crate::channels::tests::in_words;
use crate::test_phone::BOB;

impl App {
    pub(super) fn user(&self) -> UserId {
        self.login().device.matrix.session().unwrap().user_id
    }

    /// The channel of the community `space` in which everybody writes.
    async fn general(&self, world: &World, space: &RoomId) -> RoomId {
        let communities = self.modules().await.communities;
        let find = async || {
            let view = communities.engine().await.view(space)?;
            let channel = view.channels.into_iter().find(|channel| channel.key == "general");
            channel?.room
        };
        in_time(world, async || find().await.is_some()).await;
        find().await.unwrap()
    }

    /// Writes in `room`, once this phone knows who gets it.
    async fn writes(&self, world: &World, room: &RoomId, body: &str) {
        let matrix = self.login().device.matrix;
        let content = json!({ "msgtype": "m.text", "body": body });
        let send = || matrix.send_message(room, "m.room.message", content.clone());
        in_time(world, async || send().await.is_ok()).await;
    }

    /// Waits until the archive has `messages` of `room`, and `unread` that
    /// the user has not seen.
    async fn has(&self, world: &World, room: &RoomId, messages: &[&str], unread: u64) {
        let archive = self.modules().await.archive;
        let conversation = ConversationId::of_channel(room);
        in_time(world, async || {
            let latest = Window::Latest { limit: 100 };
            let there = archive.messages(&conversation, latest).await.unwrap_or_default();
            let there: Vec<_> = there.iter().map(in_words).collect();
            there == messages && archive.total_unread().await.unwrap() == unread
        })
        .await;
    }
}

#[tokio::test]
async fn the_messages_of_a_channel_come_in() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let space = alice.create_community_for(JoinMode::Approval).await.space_id;
    let room = alice.general(&world, &space).await;
    let server = world.server.matrix();
    for room in [&space, &room] {
        server.force_join(room, &bob.user()).unwrap();
    }

    // The key of a message comes later than the message.
    server.delay_room_keys(&room, &bob.user()).unwrap();
    alice.writes(&world, &room, "one").await;
    alice.has(&world, &room, &["one"], 0).await;
    bob.has(&world, &room, &["KeyMissing"], 1).await;
    server.deliver_room_keys(&room, &bob.user()).unwrap();
    bob.has(&world, &room, &["one"], 1).await;

    // It comes, and the app is closed before anybody could look.
    let user = alice.user();
    server.delay_room_keys(&room, &user).unwrap();
    bob.writes(&world, &room, "two").await;
    bob.has(&world, &room, &["one", "two"], 0).await;
    alice.has(&world, &room, &["one", "KeyMissing"], 1).await;
    let phone = alice.close().await;
    server.deliver_room_keys(&room, &user).unwrap();
    let alice = App::open(&world, phone).await;
    alice.has(&world, &room, &["one", "two"], 1).await;

    // To a new phone it is all old.
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.account.complete_takeover().await.unwrap();
    new.has(&world, &room, &["…"], 0).await;
    bob.writes(&world, &room, "three").await;
    // Without the recovery key it does not get those of others.
    new.has(&world, &room, &["…", "KeyMissing"], 1).await;
}

/// Also on a phone that hears of the community and of their messages at the
/// same time.
#[tokio::test]
async fn whoever_has_written_keeps_a_name() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let community = alice.create_community_for(JoinMode::Open).await;
    let (space, me, them) = (&community.space_id, alice.user(), bob.user());
    let room = alice.general(&world, space).await;
    let server = world.server.matrix();
    server.set_global_name(&them, Some("Bob")).unwrap();
    for room in [space, &room] {
        server.force_join(room, &them).unwrap();
    }
    bob.writes(&world, &room, "hello").await;
    alice.has(&world, &room, &["…", "hello"], 1).await;

    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.account.complete_takeover().await.unwrap();
    new.has(&world, &room, &["…"], 0).await;
    bob.writes(&world, &room, "bye").await;
    new.has(&world, &room, &["…", "bye"], 1).await;
    let theirs = bob.modules().await.communities;
    theirs.engine().await.leave(space).await.unwrap();
    let archive = new.modules().await.archive;
    let name = async || {
        let kept = KeptCommunities::read(&*archive, me.clone()).await.unwrap();
        let sender = kept.sender(space, &them)?;
        sender.role.is_none().then_some(sender.display_name)?
    };
    in_time(&world, async || name().await.as_deref() == Some("Bob")).await;
}

/// Whoever tells the user of a message while the app is not open goes by the
/// archive.
#[tokio::test]
async fn the_archive_has_what_a_notification_needs() {
    for join_mode in [JoinMode::Open, JoinMode::Approval] {
        let world = World::new();
        let alice = App::set_up(&world, ALICE).await;
        let bob = App::set_up(&world, BOB).await;
        let space = alice.create_community_for(join_mode).await.space_id;
        let room = alice.general(&world, &space).await;
        for room in [&space, &room] {
            world.server.matrix().force_join(room, &bob.user()).unwrap();
        }
        alice.writes(&world, &room, "one").await;
        // Where nothing is encrypted he can look at what was there before.
        let there: &[_] = match join_mode {
            JoinMode::Open => &["…", "one"],
            _ => &["one"],
        };
        bob.has(&world, &room, there, 1).await;

        let Modules { archive, channels, .. } = bob.modules().await;
        let matrix = bob.login().device.matrix;
        let kept = async |room: &RoomId| KeptChannel::read(&*archive, room).await.unwrap();
        // What the communities write comes in its own time.
        in_time(&world, async || {
            matrix.key_rule(&room).is_some() && kept(&room).await.is_some()
        })
        .await;
        let elsewhere = RoomId::new("!elsewhere");
        assert!(kept(&elsewhere).await.is_none());
        let kept = kept(&room).await.unwrap();
        let rule = match join_mode {
            JoinMode::Open => KeyRule::Unencrypted,
            _ => KeyRule::Community { space },
        };
        assert_eq!(kept.rule, rule);
        assert_eq!(matrix.key_rule(&room), Some(rule));
        assert_eq!(kept.community.name(), Some("Book club"));

        let is_news = async |me: UserId, event: &RoomEvent| KeptChannel::is_news(&*archive, &me, event).await.unwrap();
        let latest = Window::Latest { limit: 1 };
        let there = archive
            .messages(&ConversationId::of_channel(&room), latest)
            .await
            .unwrap();
        let [message] = there.as_slice() else {
            panic!("a message")
        };
        let mut event = matrix.event(&room, message.event_id.as_ref().unwrap()).await.unwrap();
        // Bob has not looked yet, and alice need not hear what she wrote.
        assert!(is_news(bob.user(), &event).await);
        assert!(!is_news(alice.user(), &event).await);
        channels.mark_read(&room, &message.id).await.unwrap();
        assert!(!is_news(bob.user(), &event).await);

        // One that the app has not heard of yet.
        event.event_id = "$new".into();
        assert!(is_news(bob.user(), &event).await);
        event.event_type = "m.reaction".to_owned();
        assert!(!is_news(bob.user(), &event).await);
    }
}
