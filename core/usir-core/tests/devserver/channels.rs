// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of the channels on whole apps, each with its own server. What
//! becomes of which event is tested with fakes (`src/channels/tests.rs`); here
//! is that the real servers show the channels the way that goes by, also one
//! that hears of a channel only through the other.

use usir_community::{Change, Role};
use usir_core::channels::{Start, is_copy, start};
use usir_testkit::block_on;
use usir_types::archive::{MessageRecord, Mutation, TimelineNote, Window};
use usir_types::clock::timeout;
use usir_types::matrix::codes::KEY_RULE_MISSING;
use usir_types::{Archive, ConversationId, ErrorKind, EventId, MatrixGateway, MessageId, RoomId};

use super::account::Phone;
use super::apps::{STEP, eventually};
use super::online::App;
use super::*;

/// How many of a channel's events a sync brings (`MatrixConfig::timeline_limit`).
const A_SYNC: usize = 50;

/// How many of them the first one of a new phone does.
const FIRST_SYNC: usize = usir_matrix::FEW_EVENTS as usize;

pub(super) fn text(body: &str) -> Value {
    json!({ "msgtype": "m.text", "body": body })
}

/// What `message` says, and what this phone thinks of that; "…" for a gap.
fn in_words(message: &MessageRecord) -> String {
    match message.note() {
        Some(TimelineNote::Members { users, change, .. }) => return format!("{change:?}: {users:?}"),
        Some(TimelineNote::Renamed { name }) => return format!("Renamed: {name}"),
        Some(note) => return format!("{note:?}"),
        None => {}
    }
    let marks = message.marks();
    let what = match (marks.gap, message.recalled_by(), marks.unreadable) {
        (Some(_), ..) => "…".to_owned(),
        (_, Some(by), _) => format!("recalled by {by:?}"),
        (_, _, Some(why)) => format!("{why:?}"),
        _ => message.content["body"].as_str().unwrap().to_owned(),
    };
    match marks.doubt {
        Some(doubt) => format!("{what}, {doubt:?}"),
        None => what,
    }
}

impl App {
    pub(super) fn matrix(&self) -> Arc<dyn MatrixGateway> {
        self.account.state().login.unwrap().device.matrix
    }

    fn archive(&self) -> Arc<dyn Archive> {
        self.account.state().archive.unwrap()
    }

    /// The channel of `community` in which everybody writes.
    pub(super) async fn general(&self, community: &CommunityRef) -> RoomId {
        self.channel(community, "general").await
    }

    pub(super) async fn channel(&self, community: &CommunityRef, key: &str) -> RoomId {
        let space = &community.space_id;
        let find = self.online.with(|modules| async move {
            let view = modules.communities.engine().await.view(space);
            let channels = view.into_iter().flat_map(|view| view.channels);
            let room = channels
                .filter(|channel| channel.key == key)
                .find_map(|channel| channel.room);
            Ok(room)
        });
        find.await.unwrap().expect("the channel has a room")
    }

    /// Writes a message, once this phone knows the channel. It goes out by
    /// itself.
    async fn submits(&self, room: &RoomId, content: Value) -> MessageId {
        self.submits_with(room, content, |_| Vec::new()).await
    }

    /// The same with the `files` that belong to it.
    pub(super) async fn submits_with(
        &self,
        room: &RoomId,
        content: Value,
        files: impl Fn(&MessageId) -> Vec<Mutation> + Sync,
    ) -> MessageId {
        let says = async {
            loop {
                let (content, files) = (content.clone(), &files);
                let says = self
                    .online
                    .with(|modules| async move { modules.channels.send_with(room, content, files).await });
                match says.await {
                    Err(e) if e.kind == ErrorKind::NotFound => SystemClock.sleep(Duration::from_millis(100)).await,
                    said => return said.expect("this phone takes the message"),
                }
            }
        };
        let said = timeout(&SystemClock, STEP, says).await;
        said.expect("this phone knows the channel")
    }

    /// Waits until the server has the message, and gives its event.
    pub(super) async fn has_sent(&self, room: &RoomId, message: &MessageId) -> EventId {
        let (archive, conversation) = (self.archive(), ConversationId::of_channel(room));
        let sent = async {
            loop {
                let message = archive.message(&conversation, message).await.unwrap();
                if let Some(event) = message.expect("it stays").event_id {
                    return event;
                }
                SystemClock.sleep(Duration::from_millis(100)).await;
            }
        };
        let sent = timeout(&SystemClock, STEP, sent).await;
        sent.expect("the message goes out")
    }

    pub(super) async fn writes(&self, room: &RoomId, content: Value) -> EventId {
        let message = self.submits(room, content).await;
        self.has_sent(room, &message).await
    }

    /// Has the server take a message for a channel or a private chat, and not
    /// the app, once this phone knows the room and who gets it.
    pub(super) async fn posts(&self, room: &RoomId, content: Value) -> EventId {
        let matrix = self.matrix();
        let sends = async {
            loop {
                match matrix.send_message(room, "m.room.message", content.clone()).await {
                    Err(e) if e.kind == ErrorKind::NotFound || e.code == KEY_RULE_MISSING => {
                        SystemClock.sleep(Duration::from_millis(100)).await;
                    }
                    sent => return sent.expect("the server takes the message"),
                }
            }
        };
        let sent = timeout(&SystemClock, STEP, sends).await;
        sent.expect("this phone knows the room")
    }

    async fn messages(&self, room: &RoomId) -> Vec<MessageRecord> {
        let latest = Window::Latest { limit: 100 };
        let messages = self.archive().messages(&ConversationId::of_channel(room), latest).await;
        match messages {
            Err(e) if e.kind == ErrorKind::NotFound => Vec::new(),
            messages => messages.unwrap(),
        }
    }

    /// The messages of `room` in words, and how many of them are unread.
    async fn stands(&self, room: &RoomId) -> (Vec<String>, u32) {
        let shown = self.messages(room).await.iter().map(in_words).collect();
        let unread = self.archive().unread(&ConversationId::of_channel(room)).await;
        (shown, unread.unwrap_or_default())
    }

    /// Waits until `room` stands like that.
    #[track_caller]
    pub(super) fn comes_to<'a>(
        &'a self,
        room: &'a RoomId,
        messages: &[&str],
        unread: u32,
    ) -> impl Future<Output = ()> + 'a {
        let expected = (messages.iter().map(|&message| message.to_owned()).collect(), unread);
        let caller = std::panic::Location::caller();
        async move {
            let waits = async {
                while self.stands(room).await != expected {
                    SystemClock.sleep(Duration::from_millis(100)).await;
                }
            };
            let waited = timeout(&SystemClock, STEP, waits).await;
            let now = self.stands(room).await;
            assert!(waited.is_ok(), "{caller}: {expected:?} is {now:?}");
        }
    }

    /// The user changes something about `community`, as its owner.
    async fn changes(&self, community: &CommunityRef, change: Change) {
        let space = &community.space_id;
        let changed = self
            .online
            .with(|modules| async move { modules.communities.engine().await.change(space, change).await });
        changed.await.unwrap();
    }

    /// The user takes back the message, or deletes it as an admin.
    pub(super) async fn deletes(&self, room: &RoomId, message: &MessageId) {
        let deleted = self
            .online
            .with(|modules| async move { modules.channels.delete(room, message).await });
        deleted.await.unwrap();
    }

    /// Has everything from before the first message fetched, and gives why
    /// there is no more.
    async fn fetches_all_older(&self, room: &RoomId) -> Start {
        // On a new phone the community can be there before its channels are,
        // and then there is nothing yet to go back from.
        let id = &ConversationId::of_channel(room);
        eventually("the channel is here", async || {
            self.archive().conversation(id).await.unwrap().is_some()
        })
        .await;
        for _ in 0..10 {
            if let Some(start) = start(&*self.archive(), room).await.unwrap() {
                return start;
            }
            let older = self
                .online
                .with(|modules| async move { modules.channels.fetch_older(room).await });
            older.await.unwrap();
        }
        panic!("the channel has no beginning: {:?}", self.stands(room).await);
    }

    /// Leaves `community`. What the phone has of it stays there.
    async fn leaves(&self, community: &CommunityRef) {
        let space = &community.space_id;
        let left = self
            .online
            .with(|modules| async move { modules.communities.engine().await.leave(space).await });
        left.await.unwrap();
    }

    /// Leaves `community`, and deletes it from this phone at once.
    async fn leaves_and_deletes(&self, community: &CommunityRef) {
        let space = &community.space_id;
        let deleted = self.online.with(|modules| async move {
            modules.communities.engine().await.leave(space).await?;
            modules.forget_community(space).await
        });
        deleted.await.unwrap();
    }

    /// Waits until the archive has nothing about `community` and its channel
    /// `room`. What was under way when it was deleted may still come.
    async fn has_nothing_of(&self, community: &CommunityRef, room: &RoomId) {
        let archive = &self.archive();
        let about = &[&community.space_id, room].map(RoomId::as_str);
        eventually("the phone has nothing of it", async || {
            let mut records = archive.records("community", "").await.unwrap();
            records.append(&mut archive.records("channel", "").await.unwrap());
            let is_known = records
                .iter()
                .any(|(key, _)| about.iter().any(|room| key.contains(room)));
            let channel = archive.conversation(&ConversationId::of_channel(room)).await;
            !is_known && channel.unwrap().is_none()
        })
        .await;
    }

    /// Has what is missing at the last gap fetched.
    async fn fills_the_last_gap(&self, room: &RoomId) {
        let messages = self.messages(room).await;
        let gap = messages.iter().rfind(|message| message.marks().gap.is_some());
        let gap = gap.expect("something is missing").id.clone();
        let filled = self
            .online
            .with(|modules| async move { modules.channels.fill_gap(room, &gap).await });
        filled.await.unwrap();
    }
}

/// The operator of the first server acts as the account that has created its
/// communities, and removes `user` from the space of one.
async fn operator_removes(server: &DevServer, user: &UserId, space: &RoomId) {
    let services = concat!(env!("CARGO_MANIFEST_DIR"), "/../../server/deploy/dev/compose.yaml");
    let query = "select token from access_tokens where user_id like '@usir-service:%' limit 1";
    let read = std::process::Command::new("docker")
        .args(["compose", "-f", services, "exec", "-T", "hs1-db"])
        .args(["psql", "-U", "synapse", "-d", "synapse", "-Atc", query])
        .output();
    let token = String::from_utf8(read.unwrap().stdout).unwrap();
    let path = format!("/_matrix/client/v3/rooms/{space}/kick");
    let removed = server.post_json(&path, token.trim(), &json!({ "user_id": user })).await;
    removed.unwrap();
}

/// Waits until the server of `access_token` has `event` as the latest message
/// of `room`.
async fn arrives(server: &SynapseHarness, access_token: &str, room: &RoomId, event: &EventId) {
    let path = format!("/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=1");
    let arrives = async {
        loop {
            let latest = server.dev.get_json(&path, access_token).await.unwrap();
            if latest["chunk"][0]["event_id"] == event.as_str() {
                return;
            }
            SystemClock.sleep(Duration::from_millis(100)).await;
        }
    };
    let waited = timeout(&SystemClock, STEP, arrives).await;
    assert!(waited.is_ok(), "{event} does not get to the other server");
}

/// Nobody needs a key for a community that anybody can join, so a new phone
/// gets everything that the server still has.
#[test]
fn an_open_channel_is_all_there_on_a_new_phone() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = alice.create_community(JoinMode::Open).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        alice.writes(room, text("before")).await;
        // The server made the channel and then let its owner in, which is
        // little enough for one sync.
        alice.comes_to(room, &["before"], 0).await;
        assert_eq!(alice.fetches_all_older(room).await, Start::Beginning);

        // Whoever joins has nothing to catch up on. What was before is not on
        // a server that has only just come into the room.
        bob.join(&community).await;
        bob.has_community(&community, Role::Member).await;
        bob.comes_to(room, &["…"], 0).await;
        assert_eq!(bob.fetches_all_older(room).await, Start::Beginning);
        bob.comes_to(room, &["before"], 0).await;

        // Bob's app is closed while more is written than a sync brings.
        let (bobs_name, token) = (bob.user(), bob.matrix().session().unwrap().access_token);
        drop(bob);
        let numbers: Vec<String> = (1..=A_SYNC + 4).map(|number| number.to_string()).collect();
        let mut last = None;
        for number in &numbers {
            last = Some(alice.submits(room, text(number)).await);
        }
        let last = last.unwrap();
        arrives(&second, &token, room, &alice.has_sent(room, &last).await).await;
        let bob = App::open(&bobs).await;
        let mut all: Vec<&str> = numbers.iter().map(String::as_str).collect();
        all.insert(0, "before");
        let end = numbers.len();
        bob.comes_to(room, &[&["before", "…"], &all[5..]].concat(), 50).await;
        bob.fills_the_last_gap(room).await;
        bob.comes_to(room, &all, 54).await;

        alice.deletes(room, &last).await;
        all[end] = "recalled by Sender";
        bob.comes_to(room, &all, 53).await;
        alice.comes_to(room, &all, 0).await;

        let login = second.dev.login_as(bobs_name.localpart().unwrap()).await.unwrap();
        let new = Phone::new(&second);
        let new = App::of(&new, login).await;
        // The servers do not show any more that there was another one, only
        // that something was taken back.
        let shown = &all[end + 2 - FIRST_SYNC..end];
        new.comes_to(room, &[&["…"], shown].concat(), 0).await;
        assert_eq!(new.fetches_all_older(room).await, Start::Beginning);
        new.comes_to(room, &all[..end], 0).await;
    });
}

/// What the approver hands over, what comes later, and what a server makes of
/// the encrypted messages that it has.
#[test]
fn an_encrypted_channel_says_whose_its_messages_are() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = alice.create_community(JoinMode::Approval).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        alice.writes(room, text("before")).await;
        bob.apply(&community).await;
        alice.approve(&community, &bob.user()).await;
        bob.has_community(&community, Role::Member).await;
        bob.comes_to(room, &["…"], 0).await;
        assert_eq!(bob.fetches_all_older(room).await, Start::Beginning);
        bob.comes_to(room, &["before, HandedOver"], 0).await;

        let after = alice.writes(room, text("after")).await;
        bob.comes_to(room, &["before, HandedOver", "after"], 1).await;

        // The server sends it around once more, and says that it is gone.
        let token = alice.matrix().session().unwrap().access_token;
        let path = format!("/_matrix/client/v3/rooms/{room}/event/{after}");
        let sent = first.dev.get_json(&path, &token).await.unwrap();
        assert_eq!(sent["type"], "m.room.encrypted");
        let path = format!("/_matrix/client/v3/rooms/{room}/send/m.room.encrypted/again");
        let copy = first.dev.put_json(&path, &token, &sent["content"]).await.unwrap();
        let copy = EventId::new(copy["event_id"].as_str().unwrap());
        alice.matrix().redact(room, &after).await.unwrap();
        alice.writes(room, text("last")).await;
        bob.comes_to(room, &["before, HandedOver", "after", "last"], 2).await;
        alice.comes_to(room, &["before", "after", "last"], 0).await;
        let copy = bob.matrix().event(room, &copy).await.unwrap();
        assert_eq!(copy.content["body"], "after");
        assert!(is_copy(&*bob.archive(), &copy).await.unwrap());
    });
}

/// Whoever takes a message back says so in an encrypted one as well. Nobody
/// gets to see that one, and no phone rings for it.
#[test]
fn what_was_taken_back_goes_from_all_phones() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (mut alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = alice.create_community(JoinMode::Approval).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        bob.apply(&community).await;
        alice.approve(&community, &bob.user()).await;
        bob.has_community(&community, Role::Member).await;
        bob.comes_to(room, &["…"], 0).await;
        let pushkey = bob.takes_pushes().await;

        let one = alice.submits(room, text("one")).await;
        let mut sent = vec![alice.has_sent(room, &one).await];
        bob.comes_to(room, &["…", "one"], 1).await;
        let two = bob.writes(room, text("two")).await;
        alice.comes_to(room, &["one", "two"], 1).await;

        // The app is closed at once.
        alice.deletes(room, &one).await;
        drop(alice);
        alice = App::open(&alices).await;
        bob.comes_to(room, &["…", "recalled by Sender", "two"], 0).await;
        // She is the owner of the community.
        alice.deletes(room, &MessageId::of_event(&two)).await;
        sent.push(alice.writes(room, text("three")).await);
        let all = ["…", "recalled by Sender", "recalled by Admin", "three"];
        bob.comes_to(room, &all, 1).await;
        alice.comes_to(room, &all[1..], 0).await;

        // The server tells the phone about the messages in their order.
        let pushed = async || {
            let signals = second.dev.pushes(&pushkey).await.unwrap();
            let events = signals.iter().filter_map(|signal| signal["event_id"].as_str());
            events.map(EventId::new).collect::<Vec<_>>()
        };
        eventually("the last one does not come", async || {
            pushed().await.last() == sent.last()
        })
        .await;
        assert_eq!(pushed().await, sent);

        // What a phone cannot read may be such a message, too.
        let login = second.dev.login_as(bob.user().localpart().unwrap()).await.unwrap();
        let new = Phone::new(&second);
        let new = App::of(&new, login).await;
        new.comes_to(room, &["…", "KeyMissing"], 0).await;
    });
}

/// A phone was off meanwhile. By the time that it hears of it, the admin is
/// none any more.
#[test]
fn what_a_former_admin_deleted_goes_from_all_phones() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs, carols) = (Phone::new(&first), Phone::new(&second), Phone::new(&first));
        let (alice, bob, carol) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second),
            App::of_new_account(&carols, &first)
        );
        let community = alice.create_community(JoinMode::Approval).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        for member in [&bob, &carol] {
            member.apply(&community).await;
            alice.approve(&community, &member.user()).await;
            member.has_community(&community, Role::Member).await;
        }
        alice.changes(&community, Change::MakeAdmin(bob.user())).await;
        bob.has_community(&community, Role::Admin).await;
        let one = alice.writes(room, text("one")).await;
        bob.comes_to(room, &["…", "one"], 1).await;
        // Her server has all that there is of the channel.
        carol.comes_to(room, &["one"], 1).await;

        drop(carol);
        bob.deletes(room, &MessageId::of_event(&one)).await;
        alice.comes_to(room, &["recalled by Admin"], 0).await;
        alice.changes(&community, Change::RevokeAdmin(bob.user())).await;
        eventually("he may still delete messages", async || {
            let levels = alice.matrix().state(room, "m.room.power_levels", "").await;
            let levels = levels.unwrap().expect("every channel has them");
            levels["users"].get(bob.user().as_str()).is_none_or(|level| *level == 0)
        })
        .await;
        let carol = App::open(&carols).await;
        carol.comes_to(room, &["recalled by Admin"], 0).await;
    });
}

/// The app is closed at any moment while the messages go out, and goes on with
/// them when it is opened again. The server has each of them once.
#[test]
fn what_was_written_goes_once_although_the_app_is_closed() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let (alices, bobs) = (Phone::new(&server), Phone::new(&server));
        let (mut alice, bob) = tokio::join!(
            App::of_new_account(&alices, &server),
            App::of_new_account(&bobs, &server)
        );
        let community = alice.create_community(JoinMode::Approval).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        bob.apply(&community).await;
        alice.approve(&community, &bob.user()).await;
        bob.has_community(&community, Role::Member).await;
        // Nothing is new to him that is from before he came into the channel.
        eventually("Bob does not get into the channel", async || {
            start(&*bob.archive(), room).await.unwrap().is_some()
        })
        .await;

        let all = ["one", "two", "three", "four", "five", "six", "seven", "eight"];
        for (body, moment) in all.into_iter().zip(0..) {
            alice.submits(room, text(body)).await;
            SystemClock.sleep(Duration::from_millis(10 * moment)).await;
            drop(alice);
            alice = App::open(&alices).await;
        }
        bob.comes_to(room, &all, 8).await;
        alice.comes_to(room, &all, 0).await;

        let messages = bob.messages(room).await;
        let number = async |message: &MessageRecord| {
            let event = message.event_id.as_ref().unwrap();
            let event = bob.matrix().event(room, event).await.unwrap();
            let number = &event.content["org.usir.number"];
            (number["epoch"].as_u64().unwrap(), number["seq"].as_u64().unwrap())
        };
        let (epoch, first) = number(&messages[0]).await;
        assert_eq!(first, 1);
        assert_eq!(number(&messages[7]).await, (epoch, 8));
    });
}

/// The user deletes a community right after they left it, before the server
/// has told this phone of the end.
#[test]
fn a_community_that_the_user_left_goes_off_the_phone() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = alice.create_community(JoinMode::Open).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        bob.join(&community).await;
        bob.comes_to(room, &["…"], 0).await;
        alice.writes(room, text("one")).await;
        bob.comes_to(room, &["…", "one"], 1).await;

        let last = alice.writes(room, text("two")).await;
        let token = bob.matrix().session().unwrap().access_token;
        arrives(&second, &token, room, &last).await;
        bob.leaves_and_deletes(&community).await;
        bob.has_nothing_of(&community, room).await;

        // By then the syncs have brought the end of the other one.
        let own = bob.create_community(JoinMode::Open).await;
        bob.has_community(&own, Role::Owner).await;
        let elsewhere = &bob.general(&own).await;
        bob.writes(elsewhere, text("hello")).await;
        bob.comes_to(elsewhere, &["hello"], 0).await;
        bob.has_nothing_of(&community, room).await;
        drop(bob);
        let bob = App::open(&bobs).await;
        bob.has_community(&own, Role::Owner).await;
        bob.has_nothing_of(&community, room).await;

        // He comes back to a community that is new to his phone. What it shows
        // from before depends on how much his server has.
        alice.writes(room, text("three")).await;
        bob.join(&community).await;
        eventually("he is in the channel", async || !bob.messages(room).await.is_empty()).await;
        assert_eq!(bob.stands(room).await.1, 0);
        alice.writes(room, text("four")).await;
        eventually("he gets what comes now", async || {
            let (shown, unread) = bob.stands(room).await;
            shown.last().is_some_and(|last| last == "four") && unread == 1
        })
        .await;
        assert_eq!(bob.fetches_all_older(room).await, Start::Beginning);
        bob.comes_to(room, &["one", "two", "three", "four"], 1).await;
    });
}

/// While nobody of a server is in the community, that server gets nothing of it.
/// Its sync says so to whoever comes back, and their phone can get the rest.
#[test]
fn whoever_comes_back_can_read_what_was_said_meanwhile() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = alice.create_community(JoinMode::Open).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        bob.join(&community).await;
        bob.comes_to(room, &["…"], 0).await;
        alice.writes(room, text("one")).await;
        bob.comes_to(room, &["…", "one"], 1).await;

        bob.leaves(&community).await;
        alice.writes(room, text("two")).await;
        bob.join(&community).await;
        bob.comes_to(room, &["…", "one", "…"], 0).await;
        alice.writes(room, text("three")).await;
        bob.comes_to(room, &["…", "one", "…", "three"], 1).await;
        bob.fills_the_last_gap(room).await;
        bob.comes_to(room, &["one", "two", "three"], 2).await;
    });
}

/// What the owner makes of a channel, and whom the operator of the server
/// takes out, stands between the messages on both servers.
#[test]
fn a_channel_says_what_has_happened() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs, carols) = (Phone::new(&first), Phone::new(&second), Phone::new(&first));
        let (alice, bob, carol) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second),
            App::of_new_account(&carols, &first)
        );
        let community = alice.create_community(JoinMode::Open).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        for member in [&bob, &carol] {
            member.join(&community).await;
            member.has_community(&community, Role::Member).await;
        }
        bob.comes_to(room, &["…"], 0).await;
        alice.writes(room, text("one")).await;
        bob.comes_to(room, &["…", "one"], 1).await;

        let renames = Change::RenameChannel {
            key: "general".to_owned(),
            name: "Chapter two".to_owned(),
        };
        alice.changes(&community, renames).await;
        let renamed = "Renamed: Chapter two";
        bob.comes_to(room, &["…", "one", renamed], 1).await;
        alice.changes(&community, Change::JoinMode(JoinMode::Approval)).await;
        bob.comes_to(room, &["…", "one", renamed, "Encrypted"], 1).await;

        operator_removes(&first.dev, &carol.user(), &community.space_id).await;
        let removed = format!("Removed: {:?}", [carol.user()]);
        let shown = ["one", renamed, "Encrypted", &removed];
        bob.comes_to(room, &[&["…"], &shown[..]].concat(), 1).await;
        alice.comes_to(room, &shown, 0).await;

        // Nothing has come since then, so a new phone has all of it.
        let login = first.dev.login_as(alice.user().localpart().unwrap()).await.unwrap();
        let new = Phone::new(&first);
        let new = App::of(&new, login).await;
        new.has_community(&community, Role::Owner).await;
        assert_eq!(new.fetches_all_older(room).await, Start::Beginning);
        new.comes_to(room, &shown, 0).await;
    });
}
