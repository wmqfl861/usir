// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files that the app wrote once (`contracts/testvectors/backup/app/`).
//! Whoever has one reads it, and takes it into the account, with every later
//! version of the app, and so does this one. The rows in it are those of the
//! archive: what a later version cannot read in there, it does not find on a
//! phone either after an update.
//!
//! The files stay as they are, for people have files like them. What is
//! written down beside them changes only when the app is to show something
//! else. [`write_samples`] writes others, when there is something new in what
//! the app keeps.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use usir_community::Report;
use usir_core::account::LoginIdentity;
use usir_security::stored_key::StoredKey;
use usir_types::archive::{ArchiveRow, RECORD_KINDS, SETTING_KINDS, record_kind};
use usir_types::{Archive, MasterKey, MatrixGateway as _, ServerApi as _};

use super::*;
use crate::api;
use crate::api::app::NetworkKind;
use crate::api::backup::BackupOrigin;
use crate::api::chats::{ChatAlert, ChatState, ChatSummary};
use crate::api::communities::{CommunitiesApi, CommunityListDiff};
use crate::api::conversation::{
    AttachmentInfo, Mention, NewContent, NewMessage, SendState, UnreadableReason, WaitReason,
};
use crate::api::reports::{ChannelMessage, ReceivedReportListDiff, ReportReason, ReportTarget};
use crate::api::security::{ContactIdentityState, ContactRef, SecurityApi};
use crate::api::settings::{NotificationContent, SettingsApi};
use crate::communities::{self, reports};
use crate::conversation::channel::Channel;
use crate::conversation::chat::Chat;
use crate::conversation::tests::{Copies, DOT, plain};
use crate::session::tests::Screen;
use crate::session::tests::chats::{by_id, request};

/// What is written down about a file.
#[derive(Serialize, Deserialize)]
struct Sample {
    format: String,
    name: String,
    spec: String,
    description: String,
    password: String,
    /// Whose it is.
    user_id: UserId,
    /// What the server shows of this account and of those that it knows.
    accounts: Vec<OnServer>,
    /// How many rows there are of each kind.
    rows: BTreeMap<String, usize>,
    /// What the page of each conversation shows.
    pages: BTreeMap<String, Vec<String>>,
    /// What there is of each community besides.
    communities: BTreeMap<String, Value>,
    /// What else the app shows once a phone has taken the file in.
    account: Value,
}

#[derive(Serialize, Deserialize)]
struct OnServer {
    name: String,
    user_id: UserId,
    master_key: MasterKey,
    /// What a key identity says of itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    declaration: Option<Value>,
}

/// The field of the profile in which a key identity says what is its own.
const DECLARATION: &str = "org.usir.identity";

// --- What people do --------------------------------------------------------

/// Longer than anything that the engines do by themselves while an app is
/// open.
const STEP: Duration = Duration::from_millis(100);

impl Phone {
    fn communities(&self) -> CommunitiesApi {
        CommunitiesApi::new(self.core.clone())
    }

    fn user_id(&self) -> String {
        self.core.user_id().unwrap()
    }

    /// The page of a private chat.
    async fn page(&self, chat: &str) -> Arc<dyn Backend> {
        Arc::new(Chat::open(self.core.clone(), chat.to_owned()).await.unwrap())
    }

    /// The page of a channel, once the user is in there.
    async fn channel(&self, community: &str, key: &str) -> Arc<dyn Backend> {
        let community = communities::named(community).unwrap();
        for _ in 0..2000 {
            let open = Channel::open(self.core.clone(), community.clone(), key.to_owned());
            if let Ok(page) = open.await
                && page.state().next().await.is_some_and(|state| state.no_send.is_none())
            {
                return Arc::new(page);
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the user does not get in");
    }

    /// Brings this file of a message here. From phone to phone it comes by
    /// itself.
    async fn gets(&self, world: &World, page: &Arc<dyn Backend>, file: &str) {
        shows(world, page, file).await;
        if let Some(message) = find(&**page, &format!("{file}, not here]")).await {
            let conversation = Conversation::new(self.core.clone(), page.clone());
            conversation.download(message).await.unwrap();
        }
        shows(world, page, &format!("{file}, here]")).await;
    }

    /// Starts a chat with the user of `other`, who agrees.
    async fn chats_with(&self, other: &Self, note: &str) -> String {
        let chat = self.asks(other, note).await;
        let is = |state| {
            let chat = chat.clone();
            move |list: &Vec<ChatSummary>| list.iter().any(|one| one.chat_id == chat && one.state == state)
        };
        other.list().shows(is(ChatState::Incoming)).await;
        other.chats().accept_request(chat.clone(), false).await.unwrap();
        for phone in [self, other] {
            phone.list().shows(is(ChatState::Active)).await;
        }
        chat
    }

    async fn asks(&self, other: &Self, note: &str) -> String {
        let request = request(by_id(&other.user_id()), note);
        self.chats().start_chat(request).await.unwrap()
    }

    /// Its profile says this of its key identity from now on.
    async fn declares(&self, declaration: Option<Value>) {
        let says = self.core.online.with(|modules| async move {
            let matrix = &modules.login.device.matrix;
            matrix.set_profile_field(DECLARATION, declaration).await
        });
        says.await.unwrap();
    }

    /// Waits until the archive has that many records whose key begins so.
    async fn keeps(&self, world: &World, count: usize, module: &str, prefix: &str) {
        let present = self.core.online.present().await.unwrap();
        let archive = present.archive().unwrap();
        let has_them = async || archive.records(module, prefix).await.unwrap().len() == count;
        until(world, has_them).await.expect(prefix);
    }

    async fn loses_its_network(&self) {
        self.core.set_network(NetworkKind::None);
        let mut connection = self.core.online.connection();
        connection.wait_for(|now| *now == Connection::NoNetwork).await.unwrap();
    }
}

fn says(text: &str) -> NewMessage {
    plain(NewContent::Text {
        text: text.to_owned(),
        mentions: Vec::new(),
    })
}

/// Waits until it is `so`, while the time goes on.
async fn until(world: &World, so: impl AsyncFn() -> bool) -> Result<(), &'static str> {
    for _ in 0..1000 {
        if so().await {
            return Ok(());
        }
        let moment = SystemClock.sleep(Duration::from_millis(5));
        world.meanwhile(STEP, moment).await;
    }
    Err("it does not come to that")
}

/// Waits until a line of the page has `part` in it.
async fn shows(world: &World, page: &Arc<dyn Backend>, part: &str) {
    let has_it = async || lines(&**page).await.iter().any(|line| line.contains(part));
    if until(world, has_it).await.is_err() {
        panic!("{part} is not in {:?}", lines(&**page).await);
    }
}

/// The message in whose line `part` is.
async fn find(page: &dyn Backend, part: &str) -> Option<String> {
    let mut pane = Pane::of(page, WindowStart::Latest).await;
    let items = pane.items.shows(|_| true).await;
    items.iter().find_map(|item| match item {
        TimelineItem::Message { message } if line(item).contains(part) => Some(message.message_id.clone()),
        _ => None,
    })
}

/// People who have done what one does with the app, by the names that they
/// have for others. Alice, who has a key identity, and Bob, who has an email
/// address, have something of everything that the app keeps.
struct People(Vec<(&'static str, Phone)>);

impl People {
    /// Gives each an account.
    async fn on(world: &World) -> Self {
        let mut people = Vec::new();
        for name in ["Alice", "Heidi"] {
            let phone = world.phone().await;
            phone.sign_up().await;
            let set_up = phone
                .core
                .online
                .with(|modules| async move { modules.identity.set_up().await });
            set_up.await.unwrap();
            people.push((name, phone));
        }
        let addresses = ["bob", "carol", "dan", "erin", "frank", "grace", "ivan"];
        let names = ["小波", "Carol", "Dan", "Erin", "Frank", "Grace", "Ivan"];
        for (name, address) in names.into_iter().zip(addresses) {
            let phone = world.phone().await;
            phone.chats_as(world, &format!("{address}@mail.test")).await;
            people.push((name, phone));
        }
        for (name, phone) in &people {
            let user = UserId::new(phone.user_id());
            world.matrix.set_global_name(&user, Some(name)).unwrap();
        }
        Self(people)
    }

    fn phone(&self, name: &str) -> &Phone {
        let mut all = self.0.iter();
        &all.find(|(other, _)| *other == name).unwrap().1
    }

    /// Alice and Bob have met, and talk. Gives their chat.
    async fn talk(&self, world: &World) -> String {
        let [alice, bob] = ["Alice", "小波"].map(|name| self.phone(name));
        let (pictures, files) = (Copies::new(), Copies::new());
        let recovery = SecurityApi::new(bob.core.clone());
        recovery.set_recovery(recovery.generate_recovery_key()).await.unwrap();
        let profile = SettingsApi::new(bob.core.clone());
        profile.set_avatar(Some(pictures.of(DOT))).await.unwrap();

        let chat = alice.chats_with(bob, "Hello").await;
        let contact = ContactRef::Chat { chat_id: chat.clone() };
        alice.scans(Some(&contact), &bob.link().await).await.unwrap();
        bob.scans(Some(&contact), &alice.link().await).await.unwrap();
        let (hers, his) = (alice.page(&chat).await, bob.page(&chat).await);
        shows(world, &his, "Alice: Hello").await;
        let answer = NewMessage {
            reply_to: find(&*his, "Hello").await,
            ..says("你好，Alice 🙂")
        };
        his.send(answer).await.unwrap();
        shows(world, &hers, "小波: 你好，Alice 🙂 (to: Hello)").await;
        let picture = NewContent::Image {
            path: pictures.of(DOT),
            original: true,
            name: None,
        };
        hers.send(plain(picture)).await.unwrap();
        bob.gets(world, &his, "Alice: [picture, 43 bytes").await;
        let plan = files.file("计划.txt", "周日下午三点".as_bytes());
        his.send(plan).await.unwrap();
        alice.gets(world, &hers, "小波: [计划.txt, 18 bytes").await;
        let voice = NewContent::Voice {
            path: files.of(b"Hi"),
            duration_ms: 1500,
            waveform: vec![0, 100, 50],
        };
        his.send(plain(voice)).await.unwrap();
        alice.gets(world, &hers, "小波: [voice message, 2 bytes").await;
        let gone = his.send(says("Oops")).await.unwrap();
        shows(world, &hers, "小波: Oops").await;
        his.recall(gone).await.unwrap();
        shows(world, &hers, "小波: [taken back by its sender]").await;
        chat
    }

    /// Others to Alice: who has not answered yet, who asks, whose server does
    /// not say who that is, whom she does not want to hear of, who has left
    /// and is another one since, and whose phone she saw before its server
    /// had heard from it.
    async fn others(&self, world: &World) {
        let alice = self.phone("Alice");
        alice.asks(self.phone("Carol"), "I am Alice").await;
        let blocked = alice.chats_with(self.phone("Erin"), "Hi").await;
        alice.chats().block_peer(blocked).await.unwrap();

        let grace = self.phone("Grace");
        let over = alice.chats_with(grace, "Hey").await;
        grace.chats().delete_chat(over.clone()).await.unwrap();
        shows(world, &alice.page(&over).await, "(the other one left)").await;
        let code = grace.link().await;
        world.matrix.replace_identity(&UserId::new(grace.user_id())).unwrap();
        let contact = ContactRef::Chat { chat_id: over };
        let scanned = alice.scans(Some(&contact), &code).await;
        assert_eq!(scanned.map(drop).unwrap_err().code, "USIR_SECURITY_IN_PERSON_MISMATCH");

        let heidi = self.phone("Heidi");
        let declaration = heidi.declaration().await;
        heidi.declares(None).await;
        alice.scans(None, &heidi.link().await).await.unwrap();
        heidi.declares(declaration).await;

        let ivan = self.phone("Ivan");
        world.matrix.set_server_answers(&UserId::new(ivan.user_id()), false);
        ivan.asks(alice, "It is me").await;
        alice.keeps(world, 1, "dm", "request/").await;
        self.phone("Dan").asks(alice, "May I?").await;
        let asks = |list: &Vec<ChatSummary>| list.iter().any(|chat| chat.state == ChatState::Incoming);
        alice.list().shows(asks).await;
    }

    /// Alice has a community, where somebody does not behave.
    async fn read_books(&self, world: &World) -> (Arc<dyn Backend>, Arc<dyn Backend>) {
        let [alice, bob, carol] = ["Alice", "小波", "Carol"].map(|name| self.phone(name));
        let (community, room) = alice.creates_a_community().await;
        let community = community.id();
        let run_by_her = alice.communities().open_community(community.clone()).await.unwrap();
        for phone in [bob, carol] {
            let applies = phone.communities();
            applies.apply_to_community(community.clone(), None).await.unwrap();
            Screen::of(run_by_her.shown()).shows(|page| page.applications > 0).await;
            let approving = run_by_her.approve_application(phone.user_id()).await.unwrap();
            approving.wait().await.unwrap();
        }
        let hers = alice.channel(&community, "general").await;
        let (his, carols) = (
            bob.channel(&community, "general").await,
            carol.channel(&community, "general").await,
        );
        let his_part = bob.communities().open_community(community.clone()).await.unwrap();
        his_part.set_nickname(Some("小本".to_owned())).await.unwrap();

        let news = alice.channel(&community, "announcements").await;
        let everyone = Mention {
            start: 0,
            end: 4,
            target: MentionTarget::Everyone,
        };
        let when = NewContent::Text {
            text: "@所有人 周日见".to_owned(),
            mentions: vec![everyone],
        };
        news.send(plain(when)).await.unwrap();
        let books = alice.channel(&community, "files").await;
        let files = Copies::new();
        let list = files.file("书单.txt", "一本".as_bytes());
        books.send(list).await.unwrap();
        hers.send(says("欢迎！")).await.unwrap();
        shows(world, &his, "Alice: 欢迎！").await;
        his.send(says("谢谢")).await.unwrap();
        shows(world, &hers, "小本: 谢谢").await;
        carols.send(says("买一送一")).await.unwrap();
        shows(world, &his, "Carol: 买一送一").await;
        let advert = ChannelMessage {
            channel: "general".to_owned(),
            message_id: find(&*his, "买一送一").await.unwrap(),
        };
        let advert = ReportTarget::Message { message: advert };
        let reported = his_part.report(advert, ReportReason::Spam, Some("又来了".to_owned()));
        reported.await.unwrap();
        let named = communities::named(&community).unwrap();
        let has_come = async || {
            let list = reports::received(&alice.core, &named).next().await.unwrap();
            matches!(&list[..], [ReceivedReportListDiff::Reset { items }] if items.len() == 1)
        };
        until(world, has_come).await.unwrap();
        shows(world, &hers, "Carol: 买一送一").await;
        let advert = find(&*hers, "买一送一").await.unwrap();
        hers.delete(advert).await.unwrap();
        for page in [&hers, &his] {
            shows(world, page, "Carol: [taken back by an admin]").await;
        }

        // One comes without its key, when her phone has been in the channel for
        // longer than it takes the others to hear of it.
        let minutes = SystemClock.sleep(Duration::from_millis(600));
        world.meanwhile(Duration::from_secs(1), minutes).await;
        let alice_id = UserId::new(alice.user_id());
        world.matrix.delay_room_keys(&room, &alice_id).unwrap();
        let next_key = bob
            .core
            .online
            .with(|modules| async move { modules.login.device.crypto.discard_outbound_room_keys().await });
        next_key.await.unwrap();
        his.send(says("Until tomorrow")).await.unwrap();
        shows(world, &hers, "小本: [its key is missing]").await;
        (hers, his)
    }

    /// Dan has a community as well, and asks Alice to join.
    async fn invite(&self, world: &World) {
        let [alice, dan] = ["Alice", "Dan"].map(|name| self.phone(name));
        let (community, _) = dan.creates_a_community().await;
        let run_by_dan = dan.communities().open_community(community.id()).await.unwrap();
        let inviting = run_by_dan.invite(alice.user_id()).await.unwrap();
        inviting.wait().await.unwrap();
        // To the community and to its three channels.
        alice.keeps(world, 4, "dm", "invite/").await;
    }
}

/// Everything that goes into the samples.
async fn scene(world: &World) -> People {
    let people = People::on(world).await;
    let chat = people.talk(world).await;
    people.others(world).await;
    let (hers, _) = people.read_books(world).await;
    people.invite(world).await;

    // What Alice has set, and what has not gone yet.
    let [alice, bob] = ["Alice", "小波"].map(|name| people.phone(name));
    let strangers = alice.chats_with(people.phone("Frank"), "Who is this?").await;
    bob.loses_its_network().await;
    alice.chats().set_never_server(chat.clone(), Some(true)).await.unwrap();
    let page = alice.page(&chat).await;
    page.send(says("Only from phone to phone")).await.unwrap();
    shows(world, &page, "I: Only from phone to phone").await;
    alice.loses_its_network().await;
    world.matrix.stand_still(true);
    let welcome = find(&*hers, "欢迎！").await.unwrap();
    hers.recall(welcome).await.unwrap();
    alice.chats().delete_chat(strangers).await.unwrap();
    let settings = SettingsApi::new(alice.core.clone());
    settings.set_never_server(true).await.unwrap();
    settings.set_hide_ip(true).await.unwrap();
    settings.set_accept_nudges(false).await.unwrap();
    settings.set_requests_from_communities(false).await.unwrap();
    let content = NotificationContent::SenderAndText;
    settings.set_notification_content(content).await.unwrap();
    people
}

// --- What the app shows ----------------------------------------------------

/// What the page of a conversation shows, a line for each item of it.
async fn lines(page: &(impl Backend + ?Sized)) -> Vec<String> {
    let mut pane = Pane::of(page, WindowStart::Latest).await;
    let items = pane.items.shows(|_| true).await;
    items.iter().map(line).collect()
}

/// The words stay as they are in the samples, whatever the types are called.
fn line(item: &TimelineItem) -> String {
    let message = match item {
        TimelineItem::Message { message } => message,
        TimelineItem::Note { note, .. } => {
            let note = match note {
                TimelineNote::ChatStarted => "the chat started",
                TimelineNote::PeerLeft => "the other one left",
                other => panic!("{other:?}"),
            };
            return format!("({note})");
        }
        TimelineItem::Gap { .. } => return "(messages are missing)".to_owned(),
    };
    let sender = message.sender.as_ref().and_then(|sender| sender.name.as_deref());
    let who = if message.outgoing { "I" } else { sender.unwrap_or("?") };
    let what = match &message.content {
        MessageContent::Text { text, .. } => text.clone(),
        MessageContent::Image { file, .. } => format!("[picture, {}]", size(file)),
        MessageContent::Voice { file, .. } => format!("[voice message, {}]", size(file)),
        MessageContent::File { file } => format!("[{}, {}]", file.name.as_deref().unwrap_or("?"), size(file)),
        MessageContent::Recalled { by } => {
            let by = match by {
                api::conversation::RecalledBy::Sender => "its sender",
                api::conversation::RecalledBy::Admin => "an admin",
                api::conversation::RecalledBy::Operator => "the operator",
            };
            format!("[taken back by {by}]")
        }
        MessageContent::Unreadable { reason } => {
            let why = match reason {
                UnreadableReason::KeyMissing => "its key is missing",
                UnreadableReason::NotThereYet => "sent before this phone was there",
                UnreadableReason::Damaged => "it is damaged",
            };
            format!("[{why}]")
        }
        other => panic!("{other:?}"),
    };
    let quoted = message.quote.as_ref().and_then(|quote| quote.quoted.as_ref());
    let quoted = quoted.and_then(|quoted| quoted.text.as_ref());
    let to = quoted.map_or(String::new(), |text| format!(" (to: {text})"));
    let to_me = if message.mentions_me { " (mentions me)" } else { "" };
    format!("{who}: {what}{to}{to_me}")
}

fn size(file: &AttachmentInfo) -> String {
    let is_here = if file.state == AttachmentState::Local {
        "here"
    } else {
        "not here"
    };
    format!("{} bytes, {is_here}", file.size.unwrap_or(0))
}

/// What the pages show when the file at `path` is only read, and what it has of
/// the communities besides.
async fn only_read(path: &Path) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, Value>) {
    let world = World::new();
    let reader = Reader::of_file(&world, path.to_string_lossy().into_owned()).await;
    let imported = reader.contents.imported();
    assert_eq!((imported.left_out, imported.needs_update), (0, false));
    let (archive, user) = (reader.contents.archive(), reader.contents.user_id());
    let all = crate::backup::conversations(&**archive, user, world.clock.now()).await;
    let mut pages = BTreeMap::new();
    for one in all.unwrap() {
        let page = reader.opens(&ConversationId::new(one.conversation_id)).await.unwrap();
        let names: Vec<_> = one.community_name.into_iter().chain(one.name).collect();
        assert_eq!(pages.insert(names.join(" / "), lines(&*page).await), None);
    }
    let kept = KeptCommunities::read(&**archive, user.clone()).await.unwrap();
    let mut communities = BTreeMap::new();
    for community in kept.communities(world.clock.now()) {
        let space = &community.community.space_id;
        let name = |user: &UserId| {
            let sender = kept.sender(space, user).unwrap();
            sender.display_name.unwrap_or_else(|| "?".to_owned())
        };
        let about = |report: Report| {
            json!({
                "about": report.user_id.as_ref().map(name),
                "reason": report.reason,
                "comment": report.comment,
                "message": report.message.is_some(),
            })
        };
        let received = kept.received_reports(space).into_iter();
        let received = received.map(|came| json!({ "from": name(&came.reporter), "report": about(came.report) }));
        let sent = kept.sent_reports(space).into_iter().map(|sent| about(sent.report));
        let part = json!({
            "role": community.role,
            "nickname": community.nickname,
            "received_reports": received.collect::<Vec<_>>(),
            "sent_reports": sent.collect::<Vec<_>>(),
        });
        communities.insert(community.name, part);
    }
    (pages, communities)
}

/// What the app shows after a new phone has taken the file at `path` into the
/// account. Nothing more comes from the server meanwhile, which does not have
/// the rooms of the conversations: the app would say that everybody has left.
async fn taken_in(path: &Path, sample: &Sample) -> (BTreeMap<String, Vec<String>>, Value) {
    let world = World::new();
    let phone = world.phone().await;
    let file = phone.opens(&path.to_string_lossy()).await;
    let written = Timestamp::from_millis(file.info().created_at_ms);
    let since = written.saturating_duration_since(world.clock.now());
    world.clock.advance(since + Duration::from_secs(60 * 60));
    let of_file = BackupFile::open(path.to_owned(), PASSWORD).await.unwrap();
    let front = of_file.front();
    assert_eq!(front.user_id, sample.user_id);
    if file.info().can_log_in {
        let key = StoredKey::from_backup(front).unwrap().public_key();
        assert_eq!(world.server.add_key_account(&[key]), sample.user_id);
    }
    for account in &sample.accounts {
        let OnServer {
            user_id,
            name,
            master_key,
            declaration,
        } = account;
        let their_app = world.matrix.logged_in_client(&user_id.as_str()[1..]).await;
        let declares = their_app.set_profile_field(DECLARATION, declaration.clone());
        declares.await.unwrap();
        their_app.log_out().await.unwrap();
        world.matrix.set_global_name(user_id, Some(name)).unwrap();
        world.matrix.show_identity(user_id, master_key).unwrap();
    }
    if file.info().can_log_in {
        file.log_in().await.unwrap();
    } else {
        let server = world.server.api(None).address().clone();
        let granted = world.server.let_in(&sample.user_id);
        let identity = LoginIdentity::Email {
            address: "somebody@mail.test".to_owned(),
        };
        let enters = phone.core.account.enter(&server, &granted, &identity);
        enters.await.unwrap();
        file.check_origin().await.unwrap();
        assert_eq!(file.info().origin, BackupOrigin::Own);
    }
    let mut connection = phone.core.online.connection();
    connection.wait_for(|now| *now == Connection::Connected).await.unwrap();
    let device = phone.core.account.state().login.unwrap().device_id;
    let error = UsirError::network("the server does not answer");
    world.matrix.fail_syncs(&device, Some(error));

    let task = file.import_into_account(false).await.unwrap();
    let report = world.meanwhile(STEP, task.wait()).await.unwrap();
    assert_eq!((report.left_out, report.needs_update), (0, false));
    let (pages, chats) = phone.chats_now().await;
    let more_pages = phone.channels_now().await;
    let contacts = phone.contacts_now(&world, sample).await;
    let settings = phone
        .core
        .online
        .settings(&phone.core.phone_file)
        .next()
        .await
        .unwrap()
        .account;
    let report = json!({
        "conversations": report.conversations,
        "messages": report.messages,
        "message_keys": report.message_keys,
        "files": report.files,
        "unsent": report.unsent,
    });
    let settings = json!({
        "never_server": settings.never_server,
        "hide_ip": settings.hide_ip,
        "accept_nudges": settings.accept_nudges,
        "requests_from_communities": settings.requests_from_communities,
        "notification_content": format!("{:?}", settings.notification_content),
    });
    let account = json!({
        "taken_in": report,
        "chats": chats,
        "contacts": contacts,
        "settings": settings,
    });
    (pages.into_iter().chain(more_pages).collect(), account)
}

impl Phone {
    /// The pages of the private chats, and what the list says of them.
    async fn chats_now(&self) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, String>) {
        let (mut pages, mut chats) = (BTreeMap::new(), BTreeMap::new());
        for chat in self.list().shows(|_| true).await {
            let name = chat.peer_name.unwrap();
            let page = self.page(&chat.chat_id).await;
            pages.insert(name.clone(), lines(&*page).await);
            let state = match chat.state {
                ChatState::Requested => "asked",
                ChatState::Incoming => "asks",
                ChatState::Active => "talks",
                ChatState::Declined => "declined",
                ChatState::PeerLeft => "left",
            };
            let mut said = vec![state.to_owned()];
            said.extend(
                chat.request
                    .and_then(|request| request.note)
                    .map(|note| format!("note: {note}")),
            );
            said.extend(chat.blocked.then(|| "blocked".to_owned()));
            said.extend(chat.alerts.iter().map(|alert| {
                let alert = match alert {
                    ChatAlert::IdentityChanged => "another identity",
                    other => panic!("{other:?}"),
                };
                alert.to_owned()
            }));
            said.extend((chat.unread_count > 0).then(|| format!("{} unread", chat.unread_count)));
            let settings = self.settings(&chat.chat_id).shows(|_| true).await;
            said.extend((settings.never_server == Some(true)).then(|| "never through the server".to_owned()));
            let mut pane = Pane::of(&*page, WindowStart::Latest).await;
            let items = pane.items.shows(|_| true).await;
            let sent = items.iter().filter_map(|item| match item {
                TimelineItem::Message { message } => message.sending.as_ref(),
                _ => None,
            });
            let mut counts = BTreeMap::<_, usize>::new();
            for state in sent {
                let state = match state {
                    SendState::Sent => "sent",
                    SendState::Delivered => "delivered",
                    SendState::Waiting {
                        reason: WaitReason::FromBackup,
                    } => "waiting for the user",
                    other => panic!("{other:?}"),
                };
                *counts.entry(state).or_default() += 1;
            }
            said.extend(counts.into_iter().map(|(state, count)| format!("{count} {state}")));
            chats.insert(name, said.join("; "));
        }
        (pages, chats)
    }

    /// The pages of the channels.
    async fn channels_now(&self) -> BTreeMap<String, Vec<String>> {
        let mut list = communities::list(&self.core).next().await.unwrap();
        let Some(CommunityListDiff::Reset { items: all }) = list.pop() else {
            panic!("{list:?}");
        };
        let mut pages = BTreeMap::new();
        for community in all {
            let id = communities::named(&community.community_id).unwrap();
            for channel in community.channels {
                let page = Channel::open(self.core.clone(), id.clone(), channel.key).await;
                let name = format!("{} / {}", community.name, channel.name);
                pages.insert(name, lines(&page.unwrap()).await);
            }
        }
        pages
    }

    /// What the page of each contact says of the identity.
    async fn contacts_now(&self, world: &World, sample: &Sample) -> BTreeMap<String, String> {
        let security = SecurityApi::new(self.core.clone());
        let mut contacts = BTreeMap::new();
        for account in sample
            .accounts
            .iter()
            .filter(|account| account.user_id != sample.user_id)
        {
            let contact = ContactRef::User {
                user_id: account.user_id.to_string(),
            };
            let identity = world.meanwhile(STEP, security.contact_identity(contact, None)).await;
            let said = match identity {
                Ok(identity) => {
                    let state = match identity.state {
                        ContactIdentityState::Fine => "fine",
                        ContactIdentityState::Changed { .. } => "another one",
                        other => panic!("{other:?}"),
                    };
                    let mut said = vec![state];
                    said.extend(identity.verified_in_person.then_some("verified in person"));
                    said.extend(identity.not_as_scanned.then_some("not as scanned"));
                    said.join("; ")
                }
                Err(error) => format!("not asked ({})", error.code),
            };
            contacts.insert(account.name.clone(), said);
        }
        contacts
    }
}

// --- The samples -----------------------------------------------------------

/// Where they are.
fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/testvectors/backup/app")
}

/// Each with its file.
fn samples() -> Vec<(PathBuf, Sample)> {
    let files = fs::read_dir(folder()).unwrap().map(|file| file.unwrap().path());
    let mut files: Vec<_> = files
        .filter(|path| path.extension().is_some_and(|end| end == "usir"))
        .collect();
    files.sort();
    assert!(!files.is_empty());
    let all = files.into_iter().map(|path| {
        let described = fs::read(path.with_extension("json")).unwrap();
        (path, serde_json::from_slice(&described).unwrap())
    });
    all.collect()
}

fn kind_of(row: &ArchiveRow) -> String {
    match row {
        ArchiveRow::Setting { key, .. } => format!("setting {key}"),
        ArchiveRow::Record { module, key, .. } => {
            format!("record {module} {}", record_kind(module, key).unwrap().prefix)
        }
        ArchiveRow::Conversation(_) => "conversation".to_owned(),
        ArchiveRow::Unread { .. } => "unread".to_owned(),
        ArchiveRow::Message(_) => "message".to_owned(),
    }
}

/// How many rows of each kind a backup of `phone` has.
async fn rows(phone: &Phone) -> BTreeMap<String, usize> {
    let present = phone.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let (mut rows, mut after) = (BTreeMap::new(), None);
    loop {
        let some = archive.export(after.as_ref(), 100).await.unwrap();
        for row in &some {
            *rows.entry(kind_of(row)).or_default() += 1;
        }
        after = some.last().cloned();
        if after.is_none() {
            return rows;
        }
    }
}

/// `SAMPLES=2027-01-02 cargo test -p usir-ffi --lib write_samples -- --ignored`
/// writes those of that day, which nobody has written before. What they show
/// is to be looked through by eye: from then on it stays.
#[tokio::test]
#[ignore = "writes new samples"]
async fn write_samples() {
    let day = std::env::var("SAMPLES").expect("the day, for the names of the files");
    let world = World::new();
    let people = scene(&world).await;
    let somebody = world.matrix.logged_in_client("somebody").await;
    let mut accounts = BTreeMap::new();
    for (name, phone) in &people.0 {
        let user_id = UserId::new(phone.user_id());
        let account = (
            user_id.clone(),
            world.matrix.shown_identity(&user_id).unwrap(),
            somebody.profile_field(&user_id, DECLARATION).await.unwrap(),
        );
        accounts.insert(*name, account);
    }
    let whose = [("Alice", "alice", "有密钥身份"), ("小波", "bob", "用邮箱登录")];
    for (name, file, login) in whose {
        let phone = people.phone(name);
        let rows = rows(phone).await;
        let accounts = accounts
            .iter()
            .filter(|(other, _)| name == "Alice" || ["小波", "Alice", "Carol"].contains(other));
        let accounts = accounts.map(|(name, (user_id, master_key, declaration))| OnServer {
            name: (*name).to_owned(),
            user_id: user_id.clone(),
            master_key: master_key.clone(),
            declaration: declaration.clone(),
        });
        let path = folder().join(format!("{day}-{file}.usir"));
        let mut sample = Sample {
            format: "usir-testvectors-v1".to_owned(),
            name: format!("backup/app/{day}-{file}"),
            spec: "contracts/formats/backup.md".to_owned(),
            description: format!("App 在 {day} 写出来的一份备份文件（同名的 .usir），这个账号{login}。"),
            password: PASSWORD.to_owned(),
            user_id: UserId::new(phone.user_id()),
            accounts: accounts.collect(),
            rows,
            pages: BTreeMap::new(),
            communities: BTreeMap::new(),
            account: Value::Null,
        };
        let written = phone.writes_a_backup("a.usir").await;
        let written = Path::new(&written);
        (sample.pages, sample.communities) = only_read(written).await;
        let (pages, account) = taken_in(written, &sample).await;
        assert_eq!(pages, sample.pages);
        sample.account = account;
        assert!(!path.exists(), "{path:?} is there already");
        fs::copy(written, &path).unwrap();
        let described = serde_json::to_string_pretty(&sample).unwrap() + "\n";
        fs::write(path.with_extension("json"), described).unwrap();
    }
}

#[tokio::test]
async fn what_an_earlier_version_wrote_can_be_read() {
    for (path, sample) in samples() {
        let (pages, communities) = only_read(&path).await;
        assert_eq!(pages, sample.pages, "{path:?}");
        assert_eq!(communities, sample.communities, "{path:?}");
    }
}

#[tokio::test]
async fn what_an_earlier_version_wrote_goes_into_the_account() {
    for (path, sample) in samples() {
        let (pages, account) = taken_in(&path, &sample).await;
        assert_eq!(pages, sample.pages, "{path:?}");
        assert_eq!(account, sample.account, "{path:?}");
    }
}

/// Whoever adds a kind of records or settings that backup files take along
/// has people use it in [`scene`] and writes new samples.
#[test]
fn the_samples_have_every_kind_of_rows() {
    let records = RECORD_KINDS.iter().filter(|kind| kind.carried);
    let records = records.map(|kind| format!("record {} {}", kind.module, kind.prefix));
    let settings = SETTING_KINDS.iter().filter(|kind| kind.carried);
    let settings = settings.map(|kind| format!("setting {}", kind.prefix));
    let has: BTreeSet<_> = samples()
        .into_iter()
        .flat_map(|(_, sample)| sample.rows.into_keys())
        .collect();
    let is_there = |kind: &String| has.iter().any(|row| row.starts_with(kind.as_str()));
    let missing: Vec<_> = records.chain(settings).filter(|kind| !is_there(kind)).collect();
    // Only for as long as a chat's other phone is a new one.
    assert_eq!(missing, ["record dm later/"]);
}
