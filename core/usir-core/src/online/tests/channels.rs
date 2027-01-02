// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of a channel on the phones of its members.

use std::fs;

use usir_community::{KeptCommunities, Update};
use usir_media::NewFile;
use usir_testkit::matrix::FileRequest;
use usir_types::archive::Window;
use usir_types::error::codes::M_UNKNOWN;
use usir_types::matrix::{KeyRule, RoomEvent};
use usir_types::{Archive, ConversationId, ErrorKind, JoinMode, MatrixGateway, MessageId, RoomId, UsirError};

use super::modules::{PASSWORD, SECOND, TENTH, in_time, takes};
use super::standing::suspended;
use super::*;
use crate::SystemClock;
use crate::channels::tests::in_words;
use crate::channels::{KeptChannel, OutgoingState};
use crate::test_phone::BOB;

const WAITS: OutgoingState = OutgoingState::Waiting;

impl App {
    pub(super) fn user(&self) -> UserId {
        self.login().device.matrix.session().unwrap().user_id
    }

    /// The channel of the community `space` in which everybody writes.
    pub(super) async fn general(&self, world: &World, space: &RoomId) -> RoomId {
        let communities = self.modules().await.communities;
        let find = async || {
            let view = communities.engine().await.view(space)?;
            let channel = view.channels.into_iter().find(|channel| channel.key == "general");
            channel?.room
        };
        in_time(world, async || find().await.is_some()).await;
        find().await.unwrap()
    }

    /// Writes in `room`, once this phone knows that it is a channel.
    pub(super) async fn writes(&self, world: &World, room: &RoomId, body: &str) {
        let channels = self.modules().await.channels;
        let content = json!({ "msgtype": "m.text", "body": body });
        in_time(world, async || channels.send(room, content.clone()).await.is_ok()).await;
    }

    /// Sends a small file with this name there.
    async fn sends_file(&self, world: &World, room: &RoomId, name: &str) {
        let Modules { media, channels, .. } = self.modules().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chosen");
        fs::write(&path, name).unwrap();
        let what = NewFile::Other { name: name.to_owned() };
        let taken = media.take_in(&path, what).await.unwrap();
        let chat = ConversationId::of_channel(room);
        let files = |id: &MessageId| [taken.belong_to(&chat, id), taken.to_upload()].concat();
        let sends = async || channels.send_with(room, taken.content.clone(), files).await.is_ok();
        in_time(world, sends).await;
    }

    /// How far the messages of the user are that the server has not confirmed.
    async fn on_their_way(&self, room: &RoomId) -> Vec<OutgoingState> {
        let channels = self.modules().await.channels;
        let all = channels.outgoing(room).next().await.unwrap();
        all.into_iter().map(|message| message.state).collect()
    }

    /// Waits until they are in these states.
    async fn are_so_far(&self, world: &World, room: &RoomId, states: &[OutgoingState]) {
        in_time(world, async || self.on_their_way(room).await == states).await;
    }

    /// Waits until the server has all of them, however late it is by then.
    async fn has_sent_all(&self, room: &RoomId) {
        let channels = self.modules().await.channels;
        let mut outgoing = channels.outgoing(room);
        while !outgoing.next().await.unwrap().is_empty() {}
    }

    /// The user takes back what they said in `room`, or deletes it as an
    /// admin.
    async fn deletes(&self, room: &RoomId, body: &str) {
        let Modules { archive, channels, .. } = self.modules().await;
        let latest = Window::Latest { limit: 100 };
        let there = archive
            .messages(&ConversationId::of_channel(room), latest)
            .await
            .unwrap();
        let message = there.iter().find(|message| message.content["body"] == body).unwrap();
        channels.delete(room, &message.id).await.unwrap();
    }

    /// Waits until the archive has `messages` of `room`, and `unread` that
    /// the user has not seen.
    pub(super) async fn has(&self, world: &World, room: &RoomId, messages: &[&str], unread: u64) {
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

/// Nothing of it stays, whatever the server still tells of the end.
#[tokio::test]
async fn the_messages_go_with_the_community() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let community = alice.create_community_for(JoinMode::Approval).await;
    let (space, them) = (&community.space_id, bob.user());
    let room = alice.general(&world, space).await;
    for room in [space, &room] {
        world.server.matrix().force_join(room, &them).unwrap();
    }
    alice.writes(&world, &room, "one").await;
    bob.has(&world, &room, &["one"], 1).await;
    let Modules {
        archive, communities, ..
    } = bob.modules().await;
    // What the communities write comes in its own time.
    let is_kept = async || KeptChannel::read(&*archive, &room).await.unwrap().is_some();
    in_time(&world, is_kept).await;
    let deletes = || {
        let delete = |modules: Modules| async move { modules.forget_community(space).await };
        bob.online.with(delete)
    };
    assert_eq!(deletes().await.unwrap_err().kind, ErrorKind::Forbidden);
    bob.has(&world, &room, &["one"], 1).await;

    let mut updates = communities.updates_aside();
    alice.writes(&world, &room, "two").await;
    let left = communities.engine().await.leave(space).await.unwrap();
    communities.tell(left);
    updates.next().await.unwrap();
    deletes().await.unwrap();
    let told = std::iter::from_fn(|| updates.next().now_or_never().flatten());
    assert_eq!(told.flatten().last(), Some(Update::Changed(space.clone())));
    let about = [space, &room].map(RoomId::as_str);
    let has_nothing = async |app: &App| {
        let archive = app.modules().await.archive;
        for module in ["community", "channel"] {
            let records = archive.records(module, "").await.unwrap();
            let of_it = |(key, _): &&(String, _)| about.iter().any(|room| key.contains(room));
            assert_eq!(records.iter().find(of_it), None);
        }
        let channel = ConversationId::of_channel(&room);
        assert_eq!(archive.conversation(&channel).await.unwrap(), None);
    };
    has_nothing(&bob).await;
    assert_eq!(deletes().await.unwrap_err().kind, ErrorKind::NotFound);

    // The syncs go on, to one that has something else, and the app opens
    // again.
    let other = bob.create_community_for(JoinMode::Approval).await.space_id;
    let elsewhere = bob.general(&world, &other).await;
    bob.writes(&world, &elsewhere, "hello").await;
    bob.has(&world, &elsewhere, &["hello"], 0).await;
    has_nothing(&bob).await;
    drop((archive, communities, updates));
    let bob = App::open(&world, bob.close().await).await;
    bob.has(&world, &elsewhere, &["hello"], 0).await;
    has_nothing(&bob).await;
    let engine = bob.modules().await.communities.engine().await;
    assert!(engine.view(space).is_none() && engine.view(&other).is_some());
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

        // The server shows it once more as another one, which nobody can tell
        // where nothing is encrypted.
        event.event_id = "$new".into();
        assert_eq!(is_news(bob.user(), &event).await, !join_mode.encrypted());
        // One that the app has not heard of yet.
        if let Some(number) = event.content.get_mut("org.usir.number") {
            number["seq"] = json!(2);
        }
        assert!(is_news(bob.user(), &event).await);
        event.event_type = "m.reaction".to_owned();
        assert!(!is_news(bob.user(), &event).await);
    }
}

/// The user of `one` founds a community, whose channel both are in.
pub(super) async fn both_in_a_channel(world: &World, one: &App, other: &App, join_mode: JoinMode) -> RoomId {
    let space = one.create_community_for(join_mode).await.space_id;
    let room = one.general(world, &space).await;
    for room in [&space, &room] {
        world.server.matrix().force_join(room, &other.user()).unwrap();
    }
    other.general(world, &space).await
}

/// Waits for `call`, for which hardly any time goes by: the clock moves on by
/// a second for each one that this really takes. It must not stand still,
/// because no message goes sooner than a second after the last attempt.
async fn at_once<T>(world: &World, call: impl Future<Output = T>) -> T {
    let time = async {
        for _ in 0..15 {
            SystemClock.sleep(SECOND).await;
            world.clock.advance(SECOND);
        }
    };
    tokio::select! {
        done = call => done,
        () = time => panic!("it waits for its turn"),
    }
}

/// Whatever happens to the network and to the app before they are at the
/// server.
#[tokio::test]
async fn what_the_user_writes_goes_once_and_in_order() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Approval).await;
    alice.writes(&world, &room, "one").await;
    bob.has(&world, &room, &["one"], 1).await;
    alice.are_so_far(&world, &room, &[]).await;

    // Bob does not hear of the server either, but he does not write.
    world.server.set_reachable(false);
    alice.writes(&world, &room, "two").await;
    alice.are_so_far(&world, &room, &[WAITS]).await;
    takes(&world, SECOND, world.clock.sleep(620 * SECOND)).await;
    alice.writes(&world, &room, "three").await;
    alice.are_so_far(&world, &room, &[WAITS; 2]).await;
    // As soon as the server is there again, and not only when it is their
    // turn: that takes up to a minute, and a sync waits for news.
    world.server.set_reachable(true);
    alice.host.set_network(NetworkState::Cellular);
    at_once(&world, alice.has_sent_all(&room)).await;
    bob.has(&world, &room, &["one", "two", "three"], 3).await;

    // The app is closed right after the user has written something.
    world.server.set_reachable(false);
    alice.writes(&world, &room, "four").await;
    let phone = alice.close().await;
    let alice = App::open(&world, phone).await;
    alice.writes(&world, &room, "five").await;
    world.server.set_reachable(true);
    let all = ["one", "two", "three", "four", "five"];
    alice.are_so_far(&world, &room, &[]).await;
    bob.has(&world, &room, &all, 5).await;
    alice.has(&world, &room, &all, 0).await;
}

/// Somebody has come while it waited. The phone has not heard of them when the
/// app is opened, and nobody gives them the key of a message later.
#[tokio::test]
async fn whoever_has_come_meanwhile_reads_what_waited() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let space = alice.create_community_for(JoinMode::Approval).await.space_id;
    let room = alice.general(&world, &space).await;
    let (server, device) = (world.server.matrix(), alice.login().device_id);
    server.refuse_messages(Some(UsirError::network("the connection broke")));
    alice.writes(&world, &room, "one").await;
    alice.are_so_far(&world, &room, &[WAITS]).await;
    let phone = alice.close().await;
    server.refuse_messages(None);
    let bob = App::set_up(&world, BOB).await;
    for room in [&space, &room] {
        server.force_join(room, &bob.user()).unwrap();
    }

    server.fail_syncs(&device, Some(UsirError::network("it takes its time")));
    let alice = App::open(&world, phone).await;
    takes(&world, TENTH, world.clock.sleep(5 * SECOND)).await;
    assert_eq!(alice.on_their_way(&room).await, [OutgoingState::Sending]);
    server.fail_syncs(&device, None);
    takes(&world, TENTH, alice.has_sent_all(&room)).await;
    bob.has(&world, &room, &["one"], 1).await;

    // It goes all the same when the phone hears of nothing for long.
    let phone = alice.close().await;
    server.fail_syncs(&device, Some(UsirError::network("it takes its time")));
    let alice = App::open(&world, phone).await;
    alice.writes(&world, &room, "two").await;
    let ((), wait) = takes(&world, TENTH, alice.has_sent_all(&room)).await;
    assert!(wait < 15 * SECOND, "{wait:?}");
    bob.has(&world, &room, &["one", "two"], 2).await;
}

/// Bob has no phone any more, and nobody has given the room key of what Alice
/// writes then to one of his. His next one asks hers for it, and knows who
/// wrote that, unlike what it reads with the keys from the backup.
#[tokio::test]
async fn a_new_phone_gets_the_room_keys_that_the_last_one_missed() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let old = App::set_up_with_password(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &old, JoinMode::Approval).await;
    alice.writes(&world, &room, "one").await;
    old.has(&world, &room, &["one"], 1).await;
    old.account.log_out(false).await.unwrap();
    alice.writes(&world, &room, "two").await;
    alice.are_so_far(&world, &room, &[]).await;

    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, BOB).await.unwrap();
    new.recover(PASSWORD).await;
    new.account.complete_takeover().await.unwrap();
    new.has(&world, &room, &["…"], 0).await;
    let channels = new.modules().await.channels;
    channels.fetch_older(&room).await.unwrap();
    new.has(&world, &room, &["one, HandedOver", "KeyMissing"], 0).await;
    new.has(&world, &room, &["one, HandedOver", "two"], 0).await;
}

/// The server was there again before the phone heard that it had not been.
#[tokio::test]
async fn a_message_goes_again_at_once_when_its_last_attempt_was_too_early() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let space = alice.create_community_for(JoinMode::Approval).await.space_id;
    let room = alice.general(&world, &space).await;
    let server = world.server.matrix();
    server.refuse_messages(Some(UsirError::network("the connection broke")));
    alice.writes(&world, &room, "one").await;
    alice.are_so_far(&world, &room, &[WAITS]).await;
    takes(&world, SECOND, world.clock.sleep(300 * SECOND)).await;

    // The next attempt is made in here, and hears of its failure only later.
    server.hold_answers_to_messages(true);
    takes(&world, SECOND, world.clock.sleep(120 * SECOND)).await;
    server.refuse_messages(None);
    alice.host.set_network(NetworkState::Cellular);
    takes(&world, TENTH, world.clock.sleep(3 * SECOND)).await;
    server.hold_answers_to_messages(false);
    at_once(&world, alice.has_sent_all(&room)).await;
}

/// The user goes somewhere else right after writing something.
#[tokio::test]
async fn a_message_goes_while_nobody_looks_at_the_app() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Open).await;
    world.server.set_reachable(false);
    alice.writes(&world, &room, "one").await;
    alice.are_so_far(&world, &room, &[WAITS]).await;
    alice.host.set_lifecycle(LifecycleState::Background);
    takes(&world, SECOND, world.clock.sleep(60 * SECOND)).await;
    // No sync says that the server is there.
    world.server.set_reachable(true);
    let ((), wait) = takes(&world, SECOND, alice.has_sent_all(&room)).await;
    assert!(wait < 700 * SECOND, "{wait:?}");
    bob.has(&world, &room, &["…", "one"], 1).await;
}

/// The server took none any more, and says why only later.
#[tokio::test]
async fn what_the_user_writes_goes_when_a_suspension_is_over() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Approval).await;
    alice.writes(&world, &room, "one").await;
    bob.has(&world, &room, &["one"], 1).await;

    let (user, suspension) = (alice.user(), Some(suspended(&world)));
    world.server.set_suspension(&user, suspension.clone());
    let mut begun = alice.next_modules();
    begun.next().await.unwrap();
    alice.writes(&world, &room, "two").await;
    takes(&world, SECOND, alice.knows(&suspension)).await;
    takes(&world, SECOND, begun.next()).await.0.unwrap();
    let refused = OutgoingState::Failed(UsirError::suspended());
    assert_eq!(alice.on_their_way(&room).await, [refused]);
    let content = json!({ "msgtype": "m.text", "body": "three" });
    let send = async |modules: Modules| modules.channels.send(&room, content).await;
    let sent = send(alice.modules().await).await;
    assert_eq!(sent, Err(UsirError::suspended()));

    world.server.set_suspension(&user, None);
    takes(&world, SECOND, begun.next()).await.0.unwrap();
    alice.are_so_far(&world, &room, &[]).await;
    bob.has(&world, &room, &["one", "two"], 2).await;
}

/// The login ends while a message waits. The next one on this phone goes on
/// with it. The phone hears from the server that its login is over, for the
/// message or otherwise, just when the message goes.
#[tokio::test]
async fn what_waits_goes_with_the_next_login() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Open).await;
    world.server.set_reachable(false);
    alice.writes(&world, &room, "one").await;
    alice.writes(&world, &room, "two").await;
    alice.are_so_far(&world, &room, &[WAITS; 2]).await;
    world.server.matrix().expire_logins(&alice.user());
    world.server.set_reachable(true);
    alice.host.set_network(NetworkState::Cellular);
    let mut at_rest = alice.online.resting.at_rest.clone();
    let is_over = at_rest.wait_for(|stand| *stand == Some(Stand::Over));
    let _ = takes(&world, SECOND / 100, is_over).await.0.unwrap();
    assert_eq!(stands(&alice.account).0, Phase::ReadOnly);

    world.log_in(&alice.account, ALICE).await.unwrap();
    alice.are_so_far(&world, &room, &[]).await;
    bob.has(&world, &room, &["…", "one", "two"], 2).await;
}

/// The login ends while the phone waits for the answer to a message. The user
/// is not asked afterwards whether that has gone.
#[tokio::test]
async fn the_next_login_knows_what_became_of_a_message() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Open).await;
    let server = world.server.matrix();
    server.hold_answers_to_messages(true);
    alice.writes(&world, &room, "one").await;
    alice.writes(&world, &room, "two").await;
    bob.has(&world, &room, &["…", "one"], 1).await;

    let mut at_rest = alice.online.resting.at_rest.clone();
    server.expire_logins(&alice.user());
    alice.host.set_network(NetworkState::Cellular);
    let step = SECOND / 100;
    let is_read_only = async {
        while stands(&alice.account).0 != Phase::ReadOnly {
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
    };
    takes(&world, step, is_read_only).await;
    assert_ne!(*at_rest.borrow_and_update(), Some(Stand::Over));
    server.hold_answers_to_messages(false);
    let is_over = at_rest.wait_for(|stand| *stand == Some(Stand::Over));
    let _ = takes(&world, step, is_over).await.0.unwrap();

    world.log_in(&alice.account, ALICE).await.unwrap();
    alice.are_so_far(&world, &room, &[]).await;
    bob.has(&world, &room, &["…", "one", "two"], 2).await;
}

/// The app is closed before the server has heard of it. The others lose the
/// message all the same.
#[tokio::test]
async fn what_was_taken_back_goes_from_the_other_phones() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Approval).await;
    alice.writes(&world, &room, "one").await;
    bob.has(&world, &room, &["one"], 1).await;
    bob.writes(&world, &room, "two").await;
    alice.has(&world, &room, &["one", "two"], 1).await;

    world.server.set_reachable(false);
    alice.deletes(&room, "one").await;
    alice.has(&world, &room, &["recalled by Sender", "two"], 1).await;
    let phone = alice.close().await;
    bob.has(&world, &room, &["one", "two"], 0).await;
    world.server.set_reachable(true);
    let alice = App::open(&world, phone).await;
    bob.has(&world, &room, &["recalled by Sender", "two"], 0).await;

    // She is the owner of the community.
    alice.deletes(&room, "two").await;
    for app in [&alice, &bob] {
        app.has(&world, &room, &["recalled by Sender", "recalled by Admin"], 0)
            .await;
    }
    let archive = alice.modules().await.archive;
    let is_over = async || archive.records("channel", "back/").await.unwrap().is_empty();
    in_time(&world, is_over).await;
}

/// An account that the operator has suspended can say nothing any more, but it
/// can take back what it said.
#[tokio::test]
async fn a_suspended_account_can_take_its_messages_back() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Open).await;
    alice.writes(&world, &room, "one").await;
    bob.has(&world, &room, &["…", "one"], 1).await;

    let suspension = Some(suspended(&world));
    let mut begun = alice.next_modules();
    begun.next().await.unwrap();
    world.server.set_suspension(&alice.user(), suspension.clone());
    alice.host.set_network(NetworkState::Cellular);
    takes(&world, SECOND, alice.knows(&suspension)).await;
    takes(&world, SECOND, begun.next()).await.0.unwrap();
    alice.deletes(&room, "one").await;
    bob.has(&world, &room, &["…", "recalled by Sender"], 0).await;
}

/// Everything comes to rest before the server has heard that a message shows
/// a file. It keeps that only for a day then, and it may be that nobody else
/// can tell it.
#[tokio::test]
async fn the_file_of_the_last_message_stays() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Open).await;
    let server = world.server.matrix();
    let unwell = || Some(UsirError::new(ErrorKind::Unavailable, M_UNKNOWN, "502"));
    let file = || {
        let uploaded = server.file_requests().into_iter().find_map(|request| match request {
            FileRequest::Upload(uri) => Some(uri),
            _ => None,
        });
        uploaded.filter(|uri| server.file_at(uri).is_some())
    };
    server.refuse_messages(unwell());
    alice.sends_file(&world, &room, "plan.pdf").await;
    in_time(&world, async || file().is_some()).await;
    server.fail_files(unwell());
    server.refuse_messages(None);
    alice.are_so_far(&world, &room, &[]).await;
    bob.has(&world, &room, &["…", "plan.pdf"], 1).await;

    server.fail_files(None);
    let rests = takes(&world, SECOND / 100, alice.online.resting.rest()).await;
    world.clock.advance(SECOND * 60 * 60 * 24 * 2);
    assert!(file().is_some(), "the server has not heard of it");
    drop(rests);
}

/// The server went back to a backup and does not know any more that the
/// account is in the channel.
#[tokio::test]
async fn a_message_goes_into_a_channel_that_the_server_had_lost() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let room = both_in_a_channel(&world, &alice, &bob, JoinMode::Open).await;
    bob.writes(&world, &room, "one").await;
    bob.has(&world, &room, &["…", "one"], 0).await;
    world.server.matrix().lose_room(&room, &bob.user()).unwrap();
    bob.writes(&world, &room, "two").await;
    bob.are_so_far(&world, &room, &[]).await;
    alice.has(&world, &room, &["…", "one", "two"], 2).await;
}

/// The operator of a community's server can take members out of it, as the
/// account that has created it.
#[tokio::test]
async fn everybody_sees_what_the_operator_did() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let space = alice.create_community_for(JoinMode::Approval).await.space_id;
    let room = alice.general(&world, &space).await;
    let server = world.server.matrix();
    for room in [&space, &room] {
        server.force_join(room, &bob.user()).unwrap();
    }
    alice.writes(&world, &room, "hello").await;
    bob.has(&world, &room, &["hello"], 1).await;

    // What he wrote before that comes before it, also when one sync brings
    // both.
    let service = server.logged_in_client("usir-service").await;
    bob.writes(&world, &room, "bye").await;
    bob.are_so_far(&world, &room, &[]).await;
    for room in [&space, &room] {
        service.kick(room, &bob.user(), None).await.unwrap();
    }
    let line = format!("Removed: {}", bob.user().localpart().unwrap());
    let shown = ["hello", "bye", &line];
    alice.has(&world, &room, &shown, 1).await;
    // It is there once, also when the app has to ask what it has missed.
    let phone = alice.close().await;
    let alice = App::open(&world, phone).await;
    alice.writes(&world, &room, "who was that?").await;
    let shown = [&shown[..], &["who was that?"]].concat();
    alice.has(&world, &room, &shown, 0).await;
    // He sees that himself in another way.
    bob.has(&world, &room, &["hello", "bye"], 0).await;
}
