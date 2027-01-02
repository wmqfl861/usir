// SPDX-License-Identifier: AGPL-3.0-only

//! Two whole apps, each with its own server: what the syncs bring reaches the
//! direct chats and the communities, what those send reaches the other
//! phone, and all of it is there again after a restart. What a module does
//! when is tested where it is; here is that they are put together right.

use futures::StreamExt;
use futures::stream::pending;
use tokio::runtime::Handle;
use usir_community::Role;
use usir_core::online::{Connection, Place};
use usir_dm::engine::{ChatState, StartChat};
use usir_dm::view::{self, ChatView};
use usir_security::provider::SetUp;
use usir_testkit::block_on;
use usir_types::archive::Window;
use usir_types::clock::timeout;
use usir_types::{Archive, ConversationId, IdentityProvider};

use super::account::Phone;
use super::keys::{logins, new_key};
use super::online::App;
use super::*;

/// How long a step may take. Between two servers it can be many seconds.
pub(super) const STEP: Duration = Duration::from_secs(90);

/// Runs a scenario with direct chats, and waits until nothing of its apps goes
/// on. In the background they close what they had open, which gives the relays
/// their ports back: those have few, and keep the ones of a phone that just
/// goes away for ten minutes.
pub(super) fn run(scenario: impl Future<Output = ()>) {
    block_on(async {
        scenario.await;
        let runtime = Handle::current().metrics();
        let is_over = async || runtime.num_alive_tasks() == 0;
        eventually("something of the closed apps goes on", is_over).await;
    });
}

/// Waits until `so`.
pub(super) async fn eventually(what: &str, so: impl AsyncFn() -> bool) {
    let waits = async {
        while !so().await {
            SystemClock.sleep(Duration::from_millis(100)).await;
        }
    };
    let waited = timeout(&SystemClock, STEP, waits).await;
    assert!(waited.is_ok(), "{what}");
}

impl App {
    /// The app of an account that logs in with `login`.
    pub(super) async fn of(phone: &Phone, login: DevLogin) -> Self {
        let app = Self::open(phone).await;
        let granted = LoginResult {
            login_token: login.login_token,
            user_id: login.user_id,
            device_id: login.device_id,
            new_account: login.new_account,
            takeover_required: false,
            valid_for: Duration::from_secs(120),
        };
        phone.enter(&app.account, &granted).await;
        app
    }

    /// The app of a new account on `server`, once it has set itself up.
    pub(super) async fn of_new_account(phone: &Phone, server: &SynapseHarness) -> Self {
        let app = Self::of(phone, server.dev.login().await.unwrap()).await;
        app.has_set_up().await;
        app
    }

    /// The app of a new key identity on `server`, once it has set itself up.
    pub(super) async fn of_new_key(phone: &Phone, server: &Arc<SynapseHarness>) -> Self {
        let app = Self::open(phone).await;
        let backup = phone.dir.path().join("key.usir");
        new_key(&app.account, &server.address.name, backup).await;
        logins(&app.account, server).register_key(None).await.unwrap();
        app.has_set_up().await;
        app
    }

    /// Waits until the phone of a new account has set itself up.
    pub(super) async fn has_set_up(&self) {
        let set_up = self.online.with(|modules| async move { Ok(modules.set_up) });
        let set_up = set_up.await.unwrap();
        let is_ready = async || *set_up.borrow() == Some(SetUp::Ready);
        eventually("the phone does not set itself up", is_ready).await;
    }

    pub(super) fn user(&self) -> UserId {
        self.account.state().account.unwrap().user_id
    }

    /// Waits until the list of chats has `chat` as `so`, as a page would.
    pub(super) async fn shows_chat(&self, chat: &ConversationId, so: impl Fn(&ChatView) -> bool) {
        let mut lists = self.online.follow(|present| match present.archive() {
            Some(archive) => view::chats(archive.clone(), Arc::new(SystemClock)),
            None => pending().boxed(),
        });
        let shows = async {
            while let Some(list) = lists.next().await {
                if list.iter().any(|row| row.chat.id == *chat && so(&row.chat)) {
                    return;
                }
            }
        };
        let waited = timeout(&SystemClock, STEP, shows).await;
        assert!(waited.is_ok(), "{} does not see the chat like that", self.user());
    }

    /// Asks `peer` for a chat with the note "It is me", and they accept that.
    pub(super) async fn start_chat(&self, peer: &Self) -> ConversationId {
        self.start_chat_with(peer, Some("It is me")).await
    }

    /// Asks `peer` for a chat, and they accept that.
    pub(super) async fn start_chat_with(&self, peer: &Self, note: Option<&str>) -> ConversationId {
        let request = StartChat {
            peer: peer.user(),
            name: None,
            source: None,
            note: note.map(str::to_owned),
            note_via_server_confirmed: false,
        };
        let asked = self
            .online
            .with(|modules| async move { modules.chats.start_chat(request).await });
        let chat = asked.await.unwrap();
        peer.shows_chat(&chat, |view| view.state == ChatState::Incoming).await;
        peer.accept(&chat).await;
        for app in [self, peer] {
            app.is_active(&chat).await;
        }
        chat
    }

    /// Waits until both sides have agreed to `chat`.
    pub(super) async fn is_active(&self, chat: &ConversationId) {
        self.shows_chat(chat, |view| view.state == ChatState::Active).await;
    }

    async fn accept(&self, chat: &ConversationId) {
        let accepted = self
            .online
            .with(|modules| async move { modules.chats.accept(chat, false).await });
        accepted.await.unwrap();
    }

    /// The user has asked `peer` in some other way, and confirms the identity
    /// that their account shows.
    pub(super) async fn confirms(&self, peer: &UserId) {
        let confirmed = self.online.with(|modules| async move {
            let seen = modules.identity.check_contact(peer).await?;
            let shown = seen.shown().expect("the account has an identity");
            modules.identity.confirm_contact(peer, &shown).await
        });
        confirmed.await.unwrap();
    }

    pub(super) async fn send(&self, chat: &ConversationId, body: &str) {
        let Value::Object(content) = json!({ "msgtype": "m.text", "body": body }) else {
            unreachable!()
        };
        let sent = self
            .online
            .with(|modules| async move { modules.chats.send(chat, content, None).await });
        sent.await.unwrap();
    }

    /// Waits until the messages of `chat` are these.
    pub(super) async fn says(&self, chat: &ConversationId, bodies: &[&str]) {
        let what = format!("{} does not have {bodies:?}", self.user());
        eventually(&what, async || {
            let archive = self.account.state().archive.unwrap();
            let messages = archive.messages(chat, Window::Latest { limit: 100 }).await.unwrap();
            let messages = messages.iter().filter(|message| !message.is_note());
            messages.map(|message| &message.content["body"]).eq(bodies)
        })
        .await;
    }

    pub(super) async fn create_community(&self, join_mode: JoinMode) -> CommunityRef {
        let new = NewCommunity {
            name: "Book club".to_owned(),
            description: None,
            avatar: None,
            join_mode,
            retention_days: None,
        };
        let created = self.online.with(|modules| async move {
            let communities = modules.communities;
            let (community, updates) = communities.engine().await.create(new).await?;
            communities.tell(updates);
            Ok(community)
        });
        created.await.unwrap()
    }

    /// Waits until `community` is here with its three channels. Each is where
    /// the notices of its room lead.
    pub(super) async fn has_community(&self, community: &CommunityRef, role: Role) {
        let channels = async || {
            let channels = self.online.with(|modules| async move {
                let view = modules.communities.engine().await.view(&community.space_id);
                let view = view.filter(|view| view.role == role).into_iter();
                Ok(view.flat_map(|view| view.channels))
            });
            let rooms = channels.await.unwrap();
            let rooms = rooms.filter_map(|channel| Some((channel.key, channel.room?)));
            rooms.collect::<Vec<_>>()
        };
        let what = format!("{} does not have the community", self.user());
        eventually(&what, async || channels().await.len() == 3).await;
        for (key, room) in channels().await {
            let community = community.clone();
            let place = Place::Channel { community, key };
            assert_eq!(self.online.place_of(&room).await, Some(place));
        }
    }

    pub(super) async fn join(&self, community: &CommunityRef) {
        let community = community.clone();
        let joined = self.online.with(|modules| async move {
            let communities = modules.communities;
            let updates = communities.engine().await.join(community).await?;
            communities.tell(updates);
            Ok(())
        });
        joined.await.unwrap();
    }

    /// Asks to be let into `community`.
    pub(super) async fn apply(&self, community: &CommunityRef) {
        let community = community.clone();
        let applied = self.online.with(|modules| async move {
            let communities = modules.communities;
            let updates = communities.engine().await.apply(community, None).await?;
            communities.tell(updates);
            Ok(())
        });
        applied.await.unwrap();
    }

    /// Lets `applicant` into `community` and all of its channels, once they
    /// have asked for that.
    pub(super) async fn approve(&self, community: &CommunityRef, applicant: &UserId) {
        let engine = self
            .online
            .with(|modules| async move { Ok(modules.communities.engine().await) });
        let (engine, space) = (engine.await.unwrap(), &community.space_id);
        let has_asked = async || {
            let applications = engine.applications(space).unwrap_or_default();
            applications.iter().any(|application| application.user_id == *applicant)
        };
        eventually("nobody has asked to be let in", has_asked).await;
        let sent = engine.approve(space, applicant, &()).await.unwrap();
        assert_eq!((sent.invited.len(), sent.stopped), (3, None));
    }
}

/// Alice has signed up as most people do, and Bob has a key identity: both can
/// do the same. A community is on the server of who makes it.
#[test]
fn two_apps_chat_and_share_a_community() {
    run(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(App::of_new_account(&alices, &first), App::of_new_key(&bobs, &second));

        let chat = alice.start_chat(&bob).await;
        alice.send(&chat, "one").await;
        bob.says(&chat, &["It is me", "one"]).await;
        assert_eq!(bob.online.unread().next().await, Some(1), "the note is read");

        let community = alice.create_community(JoinMode::Open).await;
        assert_eq!(community.server_name, first.address.name);
        alice.has_community(&community, Role::Owner).await;
        bob.join(&community).await;
        bob.has_community(&community, Role::Member).await;
        let encrypted = bob.create_community(JoinMode::Approval).await;
        assert_eq!(encrypted.server_name, second.address.name);
        bob.has_community(&encrypted, Role::Owner).await;
        alice.apply(&encrypted).await;
        bob.approve(&encrypted, &alice.user()).await;
        alice.has_community(&encrypted, Role::Member).await;

        // Bob's app is closed for a while.
        drop(bob);
        alice.send(&chat, "two").await;
        let bob = App::open(&bobs).await;
        bob.says(&chat, &["It is me", "one", "two"]).await;
        bob.shows(Connection::Connected).await;
        bob.send(&chat, "three").await;
        alice.says(&chat, &["It is me", "one", "two", "three"]).await;
        bob.has_community(&community, Role::Member).await;
    });
}
