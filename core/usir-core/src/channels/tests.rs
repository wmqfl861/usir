// SPDX-License-Identifier: AGPL-3.0-only

//! Phones of the members of a community on a fake server. What Synapse shows
//! and the fake does not, the tests show a phone themselves
//! ([`Community::event`]).

mod cuts;
mod forget;
mod gaps;
mod joins;
mod keys;
mod notes;
mod sending;

use std::iter;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use futures::{FutureExt, StreamExt};
use serde_json::json;
use usir_media::Expected;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::ManualClock;
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::{ManualConnectivity, SeededRng};
use usir_testkit::server_api::FakeServer;
use usir_types::archive::{ConversationKind, ConversationRecord, Mutation, TimelineNote};
use usir_types::crypto::MasterKey;
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, RoomEvent, Session, StateEvent, SyncItem};
use usir_types::server_api::ServerRetention;
use usir_types::{CryptoGateway, ServerApi};

use super::*;

const SERVER: &str = "hs1.usir.test";
const SECOND: Duration = Duration::from_secs(1);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How long the server keeps the messages of a chat channel, in days.
const KEPT: u32 = 90;

fn user(name: &str) -> UserId {
    UserId::new(format!("@{name}:{SERVER}"))
}

/// What the engine of the communities was told: whose messages there are, and
/// in which rooms the server refused something. `comes_back` is what it does
/// about that.
struct Told {
    people: Mutex<Vec<(RoomId, BTreeSet<UserId>)>>,
    refuses: AtomicBool,
    lost: Mutex<Vec<RoomId>>,
    comes_back: Mutex<Box<dyn FnMut() -> Result<bool> + Send>>,
}

impl Default for Told {
    fn default() -> Self {
        Self {
            people: Mutex::default(),
            refuses: AtomicBool::default(),
            lost: Mutex::default(),
            comes_back: Mutex::new(Box::new(|| Ok(false))),
        }
    }
}

#[async_trait]
impl People for Told {
    async fn keep(&self, space: &RoomId, people: &BTreeSet<UserId>) -> Result<()> {
        if self.refuses.load(Ordering::SeqCst) {
            return Err(UsirError::internal("not now"));
        }
        self.people.lock().unwrap().push((space.clone(), people.clone()));
        Ok(())
    }

    async fn come_back(&self, room: &RoomId) -> Result<bool> {
        self.lost.lock().unwrap().push(room.clone());
        (self.comes_back.lock().unwrap())()
    }
}

/// A community with one channel.
struct Community {
    clock: Arc<ManualClock>,
    server: FakeMatrix,
    /// The same server, as it is over the network.
    network: FakeServer,
    service: FakeMatrixClient,
    info: ServerInfo,
    space: RoomId,
    room: RoomId,
    rule: KeyRule,
    phones: AtomicU64,
    /// How many requests about files a test has looked at.
    seen: AtomicU64,
}

impl Community {
    /// Its channel is there to chat, and encrypted or not.
    async fn new(encrypted: bool) -> Self {
        Self::with(encrypted, "chat", Vec::new()).await
    }

    /// Its channel is of that kind, and has `state` from the beginning.
    async fn with(encrypted: bool, kind: &str, state: Vec<StateEvent>) -> Self {
        let clock = Arc::new(ManualClock::default());
        let server = FakeMatrix::with_clock(SERVER, clock.clone());
        let network = FakeServer::new(&server);
        let mut info = network.api(None).server_info().await.unwrap();
        info.retention = ServerRetention {
            community_days_default: Some(KEPT),
            community_days_max: Some(365),
            ..ServerRetention::default()
        };
        let service = server.logged_in_client("usir-service").await;
        let room_as = |origin: Value, encrypted, state| CreateRoom {
            encrypted,
            initial_state: state,
            creation_content: [("org.usir.origin".to_owned(), origin)].into_iter().collect(),
            ..CreateRoom::default()
        };
        let origin = json!({ "v": 1, "encrypted": encrypted });
        let settings = json!({ "owner": "@olga:usir.test", "join_mode": "open" });
        let settings = StateEvent::new("org.usir.community", settings);
        let space = room_as(origin, false, vec![settings]);
        let space = service.create_room(space).await.unwrap();
        let origin = json!({ "v": 1, "space_id": space, "key": "general", "kind": kind, "encrypted": encrypted });
        let room = service.create_room(room_as(origin, encrypted, state)).await.unwrap();
        // The server lets nobody upload something for a channel that it does
        // not know.
        let status = StateEvent::new("org.usir.community.status", json!({ "channels": { "general": room } }));
        service.send_state(&space, status).await.unwrap();
        let rule = match encrypted {
            true => KeyRule::Community { space: space.clone() },
            false => KeyRule::Unencrypted,
        };
        Self {
            clock,
            server,
            network,
            service,
            info,
            space,
            room,
            rule,
            phones: AtomicU64::default(),
            seen: AtomicU64::default(),
        }
    }

    /// The server puts `name` into the community, whom nobody has invited.
    fn let_in(&self, name: &str) {
        self.clock.advance(SECOND);
        // There is an account from the first login token on.
        self.server.login_token(name);
        for room in [&self.space, &self.room] {
            self.server.force_join(room, &user(name)).unwrap();
        }
    }

    /// What the engine of the communities has about it in the archive of a
    /// phone; `None` takes that out.
    fn record(&self, value: Option<&str>) -> Mutation {
        Mutation::SetRecord {
            module: "community".to_owned(),
            key: format!("space/{}", self.space),
            value: value.map(Into::into),
        }
    }

    /// Another phone of `name`, which has not synced yet.
    async fn phone(&self, name: &str) -> Phone {
        let matrix = self.server.logged_in_client(name).await;
        let archive = Arc::new(MemoryArchive::new());
        archive.commit(vec![self.record(Some("{}"))]).await.unwrap();
        self.app(matrix, archive, Arc::default(), false)
    }

    /// The app on a phone that is logged in as `matrix` and has `archive`.
    fn app(&self, matrix: FakeMatrixClient, archive: Arc<MemoryArchive>, told: Arc<Told>, suspended: bool) -> Phone {
        let Session {
            user_id: me,
            device_id,
            access_token,
            ..
        } = matrix.session().unwrap();
        let rng: Arc<dyn Rng> = Arc::new(SeededRng::new(self.phones.fetch_add(1, Ordering::SeqCst)));
        let parts = usir_media::Parts {
            matrix: Arc::new(matrix.clone()),
            server: Arc::new(self.network.api(Some(&access_token))),
            archive: archive.clone(),
            clock: self.clock.clone(),
            rng: rng.clone(),
            connectivity: Arc::<ManualConnectivity>::default(),
        };
        let media = Media::new(parts, Expected::default());
        let parts = Parts {
            matrix: Arc::new(matrix.clone()),
            archive: archive.clone(),
            people: told.clone(),
            media: media.clone(),
            clock: self.clock.clone(),
            rng,
            server: watch::channel(Some(self.info.clone())).1,
            suspended,
        };
        Phone {
            me: me.clone(),
            room: self.room.clone(),
            rule: self.rule.clone(),
            clock: self.clock.clone(),
            matrix,
            archive,
            told,
            media,
            channels: Channels::new(parts, me, device_id),
        }
    }

    /// The first phone of `name`, who comes into the community now.
    async fn member(&self, name: &str) -> Phone {
        let phone = self.phone(name).await;
        phone.matrix.bootstrap_cross_signing().await.unwrap();
        phone.sync().await;
        self.let_in(name);
        phone.sync().await;
        phone
    }

    /// An event in the channel, one second after the last one, which no phone
    /// has sent.
    fn event(&self, id: &str, sender: &str, event_type: &str, content: Value) -> RoomEvent {
        self.clock.advance(SECOND);
        RoomEvent {
            room_id: self.room.clone(),
            event_id: EventId::new(format!("${id}")),
            sender: user(sender),
            event_type: event_type.to_owned(),
            state_key: None,
            origin_server_ts: self.clock.now(),
            content,
            encryption: EventEncryption::Plain,
            replaces: None,
            sent_as: None,
        }
    }

    /// A message that says its own ID.
    fn text(&self, id: &str, sender: &str) -> RoomEvent {
        self.event(id, sender, "m.room.message", text(id))
    }
}

fn text(body: &str) -> Value {
    json!({ "msgtype": "m.text", "body": body })
}

/// A phone of a member, with the messages of the channel. A clone is the same.
#[derive(Clone)]
struct Phone {
    me: UserId,
    room: RoomId,
    rule: KeyRule,
    clock: Arc<ManualClock>,
    matrix: FakeMatrixClient,
    archive: Arc<MemoryArchive>,
    told: Arc<Told>,
    media: Media,
    channels: Channels,
}

impl Phone {
    async fn sync(&self) {
        let items = self.matrix.sync_once(Duration::ZERO).await.unwrap();
        self.hear(&items).await;
        // The engine of the communities does that.
        if self.matrix.key_rule(&self.room).as_ref() != Some(&self.rule) {
            let _ = self.matrix.set_key_rule(&self.room, self.rule.clone()).await;
        }
        self.matrix.taken(self.matrix.position()).await.unwrap();
    }

    /// Takes in `items` as those of one sync.
    async fn hear(&self, items: &[SyncItem]) {
        let is_first = self.channels.is_new().await.unwrap();
        for news in News::of(items) {
            self.channels.take(&news, is_first).await.unwrap();
        }
        if is_first {
            self.channels.has_begun().await.unwrap();
        }
        self.channels.has_heard();
    }

    /// Hears of `events` in the timeline of the channel, with nothing missing
    /// before them.
    async fn hear_of(&self, events: &[&RoomEvent]) {
        let items: Vec<_> = events
            .iter()
            .map(|event| SyncItem::Timeline((*event).clone()))
            .collect();
        self.hear(&items).await;
    }

    /// What an old backup has of `event`, which is of `sender`: that it says
    /// `body`, and stands behind everything that is here.
    fn from_old_backup(&self, event: &EventId, sender: &Self, body: &str) -> MessageRecord {
        let mut record = MessageRecord {
            conversation: self.conversation(),
            id: MessageId::of_event(event),
            sender: sender.me.clone(),
            timestamp: self.clock.now(),
            event_id: Some(event.clone()),
            content: text(body),
        };
        assert!(record.mark_from_old_backup());
        record
    }

    /// Puts `messages` from a backup into the archive.
    async fn restores(&self, messages: impl IntoIterator<Item = MessageRecord>) {
        let mut restored: Vec<_> = messages.into_iter().map(Mutation::PutMessage).collect();
        let kept = self.archive.conversation(&self.conversation()).await.unwrap();
        if kept.is_none() {
            let kept = ConversationRecord {
                id: self.conversation(),
                kind: ConversationKind::Channel,
                room_id: Some(self.room.clone()),
                last_activity: self.clock.now(),
                data: json!({}),
            };
            restored.insert(0, Mutation::PutConversation(kept));
        }
        self.archive.commit(restored).await.unwrap();
    }

    async fn sends(&self, content: Value) -> EventId {
        self.clock.advance(SECOND);
        let sent = self.matrix.send_message(&self.room, "m.room.message", content);
        sent.await.unwrap()
    }

    async fn says(&self, body: &str) -> EventId {
        self.sends(text(body)).await
    }

    fn conversation(&self) -> ConversationId {
        ConversationId::of_channel(&self.room)
    }

    async fn messages(&self) -> Vec<MessageRecord> {
        let all = Window::Since {
            position: Timestamp::from_millis(i64::MIN),
            limit: 10_000,
        };
        let messages = self.archive.messages(&self.conversation(), all).await;
        messages.unwrap_or_default()
    }

    /// How the channel stands: its messages in words, how many of them are
    /// unread, and why there are no older ones.
    async fn stands(&self) -> Stand {
        let shown = self.messages().await.iter().map(in_words).collect();
        let unread = self.archive.unread(&self.conversation()).await.unwrap_or_default();
        (shown, unread, start(&*self.archive, &self.room).await.unwrap())
    }

    /// The first gap after the message that says `body`.
    async fn gap_after(&self, body: &str) -> MessageId {
        let messages = self.messages().await;
        let mut after = messages.iter().skip_while(|message| message.content["body"] != body);
        let gap = after.find(|message| message.marks().gap.is_some());
        gap.expect("there is a gap").id.clone()
    }

    async fn marks_read(&self, event: &EventId) {
        let message = MessageId::of_event(event);
        self.channels.mark_read(&self.room, &message).await.unwrap();
    }

    /// The messages that are new to the user, by the place up to which they
    /// have seen everything.
    async fn news(&self) -> Vec<String> {
        let read = read_up_to(&*self.archive, &self.room).await.unwrap().unwrap();
        let mut messages = self.messages().await;
        messages.retain(|message| message.timestamp > read && counts_as_unread(message, &self.me));
        messages.iter().map(in_words).collect()
    }
}

type Stand = (Vec<String>, u32, Option<Start>);

fn stand(messages: &[&str], unread: u32, start: Option<Start>) -> Stand {
    let messages = messages.iter().map(|&message| message.to_owned()).collect();
    (messages, unread, start)
}

/// What `message` says, and what this phone thinks of that; "…" for a gap.
pub(crate) fn in_words(message: &MessageRecord) -> String {
    if let Some(note) = message.note() {
        return match note {
            TimelineNote::Members { users, change, .. } => {
                let users: Vec<_> = users.iter().filter_map(UserId::localpart).collect();
                format!("{change:?}: {}", users.join(", "))
            }
            TimelineNote::Renamed { name } => format!("Renamed: {name}"),
            note => format!("{note:?}"),
        };
    }
    let marks = message.marks();
    let what = match (marks.gap, message.recalled_by(), marks.unreadable) {
        (Some(_), ..) => "…".to_owned(),
        (_, Some(by), _) => format!("recalled by {by:?}"),
        (_, _, Some(why)) => format!("{why:?}"),
        _ => message.content["body"].as_str().unwrap().to_owned(),
    };
    let deleted = if marks.deleted_by_operator { ", deleted" } else { "" };
    match marks.doubt {
        Some(doubt) => format!("{what}, {doubt:?}{deleted}"),
        None => format!("{what}{deleted}"),
    }
}

#[tokio::test]
async fn the_unread_messages_are_counted() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let mut said = Vec::new();
    for body in ["one", "two", "three"] {
        said.push(bob.says(body).await);
    }
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "one", "two", "three"], 3, None));
    assert_eq!(alice.news().await, ["one", "two", "three"]);
    let elsewhere = read_up_to(&*alice.archive, &community.space).await;
    assert_eq!(elsewhere.unwrap(), None);

    alice.marks_read(&said[1]).await;
    assert_eq!(alice.stands().await.1, 1);
    // She scrolls up again.
    alice.marks_read(&said[0]).await;
    assert_eq!(alice.stands().await.1, 1);
    assert_eq!(alice.news().await, ["three"]);
    let nowhere = MessageId::new("$nowhere");
    let refused = alice.channels.mark_read(&alice.room, &nowhere).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound);

    // Whoever answers has read what came before that.
    let tablet = community.phone("alice").await;
    tablet.sync().await;
    bob.says("four").await;
    tablet.says("five").await;
    bob.says("six").await;
    alice.sync().await;
    let all = ["…", "one", "two", "three", "four", "five", "six"];
    assert_eq!(alice.stands().await, stand(&all, 1, None));
    assert_eq!(alice.news().await, ["six"]);
    bob.sync().await;
    assert_eq!(bob.stands().await.1, 0);
}

#[tokio::test]
async fn a_message_that_is_taken_back_says_nothing_any_more() {
    let levels = json!({ "users": { user("carol").as_str(): 50 }, "users_default": 0 });
    let levels = StateEvent::new("m.room.power_levels", levels);
    let community = Community::with(false, "chat", vec![levels]).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    let (oops, spam, abuse) = (bob.says("oops").await, bob.says("spam").await, bob.says("abuse").await);
    bob.says("well").await;
    alice.sync().await;
    assert_eq!(alice.stands().await.1, 4);
    alice.marks_read(&oops).await;

    bob.matrix.redact(&community.room, &oops).await.unwrap();
    carol.matrix.redact(&community.room, &spam).await.unwrap();
    community.service.redact(&community.room, &abuse).await.unwrap();
    alice.sync().await;
    let now = [
        "…",
        "recalled by Sender",
        "recalled by Admin",
        "recalled by Operator",
        "well",
    ];
    assert_eq!(alice.stands().await, stand(&now, 1, None));

    // In the same sync, and then once more.
    let sorry = community.text("sorry", "bob");
    let recall = json!({ "redacts": sorry.event_id });
    let recall = community.event("recall", "bob", "m.room.redaction", recall);
    alice.hear_of(&[&sorry, &recall]).await;
    alice.hear_of(&[&sorry, &recall]).await;
    alice.hear_of(&[&sorry]).await;
    let now = [&now[..], &["recalled by Sender"]].concat();
    assert_eq!(alice.stands().await, stand(&now, 1, None));
}

#[tokio::test]
async fn a_sync_that_comes_again_changes_nothing() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.phone("alice").await, community.member("bob").await);
    alice.sync().await;
    community.let_in("alice");
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    for _ in 0..2 {
        alice.hear(&items).await;
        assert_eq!(alice.stands().await, stand(&["…"], 0, None));
    }
    for body in 1..=15 {
        bob.says(&body.to_string()).await;
    }
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    for _ in 0..2 {
        alice.hear(&items).await;
        let shown = ["…", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"];
        assert_eq!(alice.stands().await, stand(&shown, 10, None));
    }
}

/// The order is not that of their times, and a page can show every one.
#[tokio::test]
async fn messages_have_a_date_whatever_their_servers_say() {
    let community = Community::new(false).await;
    let alice = community.member("alice").await;
    let said = |id, millis| RoomEvent {
        origin_server_ts: Timestamp::said_by_server(millis),
        ..community.text(id, "bob")
    };
    let most = (1 << 53) - 1;
    let events = [said("1", most), community.text("2", "bob"), said("3", -most)];
    alice.hear_of(&events.each_ref()).await;
    assert_eq!(alice.stands().await, stand(&["…", "1", "2", "3"], 3, None));
    let messages = alice.messages().await;
    let times: Vec<_> = messages[1..].iter().map(MessageRecord::sent_at).collect();
    assert_eq!(times, events.map(|event| event.origin_server_ts));
    let has_dates = |message: &MessageRecord| message.timestamp.has_date() && message.sent_at().has_date();
    assert!(messages.iter().all(has_dates));
}

/// Their names are to be there with the messages, also when the app ends in
/// between.
#[tokio::test]
async fn whose_messages_come_is_known_before_the_archive_has_them() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let carol = community.member("carol").await;
    carol.says("first").await;
    for body in 1..=10 {
        bob.says(&body.to_string()).await;
    }
    let told = |people: &[&Phone]| {
        let people = people.iter().map(|phone| phone.me.clone()).collect::<BTreeSet<_>>();
        [(community.space.clone(), people)]
    };
    let was_told = || std::mem::take(&mut *alice.told.people.lock().unwrap());
    was_told();

    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    let news = News::of(&items);
    alice.told.refuses.store(true, Ordering::SeqCst);
    alice.channels.take(&news[0], false).await.unwrap_err();
    assert_eq!(alice.messages().await.len(), 1);
    alice.told.refuses.store(false, Ordering::SeqCst);
    alice.archive.fail_next_commit();
    alice.channels.take(&news[0], false).await.unwrap_err();
    assert_eq!(was_told(), told(&[&bob]));
    for _ in 0..2 {
        alice.channels.take(&news[0], false).await.unwrap();
        assert_eq!(was_told(), told(&[&bob]));
    }
    assert_eq!(alice.messages().await.len(), 11);

    let gap = alice.messages().await[0].id.clone();
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    assert_eq!(was_told(), told(&[&carol]));
    let last = alice.messages().await.pop().unwrap().id;
    alice.channels.mark_read(&community.room, &last).await.unwrap();
    assert_eq!(was_told(), []);
}

#[tokio::test]
async fn nothing_is_unread_in_a_channel_that_the_account_is_not_in() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let (alice, carol) = (community.member("alice").await, community.member("carol").await);
    bob.says("hello").await;
    alice.sync().await;
    carol.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "hello"], 1, None));

    alice.matrix.leave(&community.room).await.unwrap();
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "hello"], 0, None));

    // Nobody tells whoever was in there when the community is dissolved.
    community.server.delete_room(&community.room).unwrap();
    community.clock.advance(DAY);
    // The first sync after a while does not look for that.
    carol.sync().await;
    assert_eq!(carol.stands().await.1, 1);
    carol.sync().await;
    assert_eq!(carol.stands().await, stand(&["…", "hello"], 0, None));
}

/// Whoever shows a channel waits for that.
#[tokio::test]
async fn it_says_at_once_that_nothing_is_on_its_way() {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    let mut outgoing = bob.channels.outgoing(&community.room);
    assert_eq!(outgoing.next().now_or_never(), Some(Some(Vec::new())));
    assert_eq!(outgoing.next().now_or_never(), None);
}

#[tokio::test]
async fn other_rooms_are_left_alone() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.phone("bob").await);
    let direct = CreateRoom {
        invite: vec![alice.me.clone()],
        is_direct: true,
        ..CreateRoom::default()
    };
    let direct = bob.matrix.create_room(direct).await.unwrap();
    alice.sync().await;
    alice.matrix.join(&direct).await.unwrap();
    // The server says that somebody else has made the channel.
    let content = json!({ "room_version": "12", "org.usir.origin": {
        "v": 1, "space_id": community.space, "key": "general", "kind": "chat", "encrypted": false,
    } });
    let shown = community.server.show_creation(&community.room, &bob.me, content);
    shown.unwrap();
    community.let_in("bob");
    bob.sync().await;
    bob.says("hello").await;
    bob.sync().await;
    assert_eq!(bob.stands().await, stand(&[], 0, None));
    assert_eq!(bob.archive.conversations().await.unwrap(), []);

    // Alice has seen before what it is.
    alice.sync().await;
    assert_eq!(alice.stands().await, stand(&["…", "hello"], 1, None));
    assert_eq!(alice.archive.conversations().await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_server_has_the_last_word_on_what_an_old_backup_says() {
    says_what_the_server_has(false).await;
    // Whoever wrote the backup can say as well that the message only waits for
    // its place.
    says_what_the_server_has(true).await;
}

async fn says_what_the_server_has(unplaced: bool) {
    let community = Community::new(false).await;
    let bob = community.member("bob").await;
    community.let_in("alice");
    let (one, two, three) = (bob.says("one").await, bob.says("two").await, bob.says("three").await);
    let alice = community.phone("alice").await;
    let record = |event: &EventId, body| {
        let mut record = alice.from_old_backup(event, &bob, body);
        let marks = Marks {
            unplaced,
            ..Marks::default()
        };
        assert!(record.set_marks(&marks));
        record
    };
    let (mut first, last) = (record(&one, "forged"), record(&three, "three"));
    first.timestamp = first.timestamp.saturating_sub(2 * SECOND);
    alice.restores([first, last]).await;

    alice.sync().await;
    // Nothing says why the backup has no older ones.
    let shown = stand(&["forged", "three", "…"], 0, Some(Start::Deleted));
    assert_eq!(alice.stands().await, shown);
    let gap = alice.gap_after("three").await;
    // The user can have another one put in while they are logged in.
    community.clock.advance(60 * SECOND);
    alice.restores([record(&two, "also forged")]).await;
    assert_eq!(alice.stands().await.0, ["forged", "three", "…", "also forged"]);
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    let shown = stand(&["one", "two", "three"], 0, Some(Start::Beginning));
    assert_eq!(alice.stands().await, shown);
    assert!(!alice.messages().await.iter().any(MessageRecord::is_from_old_backup));
}
