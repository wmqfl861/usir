// SPDX-License-Identifier: AGPL-3.0-only

//! What works for whoever is logged in.

use std::collections::BTreeMap;

use futures::future::pending;
use serde_json::Value;
use usir_community::{CommunityRef, Role};
use usir_dm::delivery::Path;
use usir_dm::engine::{ChatChange, ChatState, ChatView, StartChat};
use usir_types::archive::Window;
use usir_types::crypto::RecoverySecret;
use usir_types::server_api::NewCommunity;
use usir_types::{Archive, ConversationId, IdentityProvider, JoinMode, error};

use super::*;
use crate::SystemClock;
use crate::test_phone::BOB;

impl App {
    /// The app on a phone of the account with that address, connected, once
    /// it is set up who the account is.
    async fn set_up(world: &World, email: &str) -> Self {
        Self::set_up_with_recovery(world, email).await.0
    }

    /// The same, and what the user wrote down for the next phone.
    async fn set_up_with_recovery(world: &World, email: &str) -> (Self, RecoverySecret) {
        let app = Self::open(world, Phone::new(world)).await;
        world.log_in(&app.account, email).await.unwrap();
        app.shows(Connection::Connected).await;
        let crypto = app.login().device.crypto;
        crypto.bootstrap_cross_signing().await.unwrap();
        let recovery = RecoverySecret::Key(crypto.generate_recovery_key().unwrap());
        crypto.enable_recovery(&recovery).await.unwrap();
        let identity = app.modules().await.identity;
        identity.set_up_record_key(Some(&recovery)).await.unwrap();
        (app, recovery)
    }

    /// The user types that in on this phone.
    async fn recover(&self, recovery: &RecoverySecret) {
        self.login().device.crypto.recover(recovery).await.unwrap();
        let identity = self.modules().await.identity;
        identity.receive_record_key(recovery).await.unwrap();
    }

    /// What works for the account now.
    async fn modules(&self) -> Modules {
        self.online.with(|modules| async { Ok(modules) }).await.unwrap()
    }

    /// Follows the direct chats.
    async fn chats(&self) -> Chats {
        let shown = Arc::new(Mutex::new(BTreeMap::new()));
        let mut changes = self.modules().await.chats.chats();
        let chats = Arc::clone(&shown);
        tokio::spawn(async move {
            while let Some(change) = changes.next().await {
                let mut chats = chats.lock().unwrap();
                match change {
                    ChatChange::Reset(all) => *chats = all.into_iter().map(|chat| (chat.id.clone(), chat)).collect(),
                    ChatChange::Put(chat) => drop(chats.insert(chat.id.clone(), chat)),
                    ChatChange::Removed(id) => drop(chats.remove(&id)),
                }
            }
        });
        Chats { shown }
    }

    async fn send(&self, chat: &ConversationId, body: &str) {
        let content = json!({ "msgtype": "m.text", "body": body });
        let Value::Object(content) = content else {
            unreachable!()
        };
        let sent = self
            .online
            .with(|modules| async move { modules.chats.send(chat, content, None).await });
        sent.await.unwrap();
    }

    /// What the messages of a conversation say.
    async fn says(&self, conversation: &ConversationId) -> Vec<String> {
        let latest = Window::Latest { limit: 100 };
        let messages = self
            .modules()
            .await
            .archive
            .messages(conversation, latest)
            .await
            .unwrap();
        let body = |content: &Value| content["body"].as_str().unwrap().to_owned();
        messages.iter().map(|message| body(&message.content)).collect()
    }
}

struct Chats {
    shown: Arc<Mutex<BTreeMap<ConversationId, ChatView>>>,
}

impl Chats {
    #[track_caller]
    fn is(&self, chat: &ConversationId, state: ChatState) -> impl Future<Output = ()> {
        let (shown, chat) = (Arc::clone(&self.shown), chat.clone());
        eventually(move || shown.lock().unwrap().get(&chat).is_some_and(|chat| chat.state == state))
    }
}

/// Lets time go by until `so`.
async fn in_time<F: Future<Output = bool>>(world: &World, so: impl Fn() -> F) {
    for _ in 0..2000 {
        if so().await {
            return;
        }
        world.clock.advance(Duration::from_millis(100));
        SystemClock.sleep(Duration::from_millis(5)).await;
    }
    panic!("it does not happen");
}

fn request_to(peer: &App) -> StartChat {
    StartChat {
        peer: peer.login().device.matrix.session().unwrap().user_id,
        name: None,
        source: None,
        note: Some("It is me".to_owned()),
        note_via_server_confirmed: false,
    }
}

/// `one` asks `other` for a chat, who agrees.
async fn start_chat(one: &App, other: &App) -> ConversationId {
    let request = request_to(other);
    let chat = one
        .online
        .with(|modules| async move { modules.chats.start_chat(request).await });
    let chat = chat.await.unwrap();
    other.chats().await.is(&chat, ChatState::Incoming).await;
    let accepted = other.online.with(|modules| {
        let chat = chat.clone();
        async move { modules.chats.accept(&chat, false).await }
    });
    accepted.await.unwrap();
    for app in [one, other] {
        app.chats().await.is(&chat, ChatState::Active).await;
    }
    chat
}

/// Whether the server of `app` keeps a message of it for the other side of
/// `chat`.
async fn is_on_the_server(app: &App, chat: &ConversationId) -> bool {
    let chats = app.modules().await.chats;
    let waiting = chats.progress(chat).next().await.unwrap();
    waiting.iter().any(|message| message.paths.contains(&Path::Server))
}

#[tokio::test]
async fn two_accounts_chat_with_each_other() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    alice.send(&chat, "one").await;
    in_time(&world, || async { bob.says(&chat).await == ["one"] }).await;

    // What is written while the other app is closed is there when it opens.
    let phone = bob.close().await;
    alice.send(&chat, "two").await;
    in_time(&world, || is_on_the_server(&alice, &chat)).await;
    let bob = App::open(&world, phone).await;
    in_time(&world, || async { bob.says(&chat).await == ["one", "two"] }).await;
    bob.send(&chat, "three").await;
    in_time(&world, || async { alice.says(&chat).await == ["one", "two", "three"] }).await;
}

#[tokio::test]
async fn the_communities_of_the_account_are_there() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let new = NewCommunity {
        name: "Book club".to_owned(),
        description: None,
        avatar: None,
        join_mode: JoinMode::Open,
        retention_days: None,
    };
    let login = app.login();
    let created = login.server.create_community(&new, "1").await.unwrap();
    let community = CommunityRef {
        server_name: created.server_name,
        space_id: created.space_id,
    };
    let modules = app.modules().await;
    let mut updates = modules.communities.updates();
    let engine = modules.communities.engine().await;
    modules.communities.tell(engine.join(community.clone()).await.unwrap());
    drop(engine);
    assert!(updates.next().await.is_some());
    let has_channels = |communities: Communities| {
        let space = community.space_id.clone();
        async move {
            let view = communities.engine().await.view(&space);
            view.is_some_and(|view| view.channels.len() == 3 && view.role == Role::Owner)
        }
    };
    in_time(&world, || has_channels(modules.communities.clone())).await;

    // They are there after a restart as well, without a server.
    drop((modules, updates));
    let phone = app.close().await;
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    let communities = app.modules().await.communities;
    in_time(&world, || has_channels(communities.clone())).await;
}

#[tokio::test]
async fn it_all_ends_with_the_login() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let nothing = |modules: Modules| async move {
        drop(modules);
        Ok(())
    };
    let without = app.online.with(nothing).await.unwrap_err();
    assert_eq!(without.code, error::codes::NO_SESSION);

    for email in [ALICE, BOB] {
        world.log_in(&app.account, email).await.unwrap();
        // Right after the login, too.
        let modules = app.modules().await;
        assert_eq!(modules.login.device_id, app.login().device_id);
        assert_eq!(
            Some(modules.user_id),
            app.account.state().account.map(|known| known.user_id)
        );
        let request = app.online.with(|modules| async move {
            let _modules = modules;
            pending::<Result<()>>().await
        });
        let (ended, logged_out) = tokio::join!(request, app.account.log_out(false));
        logged_out.unwrap();
        assert_eq!(ended.unwrap_err().code, error::codes::CLOSED);
        let after = app.online.with(nothing).await.unwrap_err();
        assert_eq!(after.code, error::codes::NO_SESSION);
        assert!(app.online.modules().borrow().is_none());
    }
    // Nobody holds the archive any more.
    let phone = app.close().await;
    App::open(&world, phone).await.close().await;
}

#[tokio::test]
async fn a_new_phone_answers_nobody_until_it_has_the_account() {
    let world = World::new();
    let (old, recovery) = App::set_up_with_recovery(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    new.recover(&recovery).await;
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);

    // The request goes to both.
    let request = request_to(&old);
    let chat = bob
        .online
        .with(|modules| async move { modules.chats.start_chat(request).await });
    let chat = chat.await.unwrap();
    old.chats().await.is(&chat, ChatState::Incoming).await;
    let chats = new.chats().await;
    all_rest().await;
    assert!(chats.shown.lock().unwrap().is_empty());

    // What came meanwhile is there once it has the account.
    new.account.complete_takeover().await.unwrap();
    chats.is(&chat, ChatState::Incoming).await;
}

#[tokio::test]
async fn everything_rests_and_goes_on() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;

    let rest = bob.online.rest();
    rest.stop().await.unwrap();
    assert!(bob.online.modules().borrow().is_none());
    let refused = bob.online.with(|_| async { Ok(()) }).await.unwrap_err();
    assert_eq!(refused.code, error::codes::CLOSED);
    // Nothing comes in, and it stays like that also with another network.
    alice.send(&chat, "meanwhile").await;
    in_time(&world, || is_on_the_server(&alice, &chat)).await;
    bob.host.set_network(NetworkState::Cellular);
    for _ in 0..10 {
        world.clock.advance(Duration::from_secs(30));
        all_rest().await;
    }
    let archive = bob.account.state().archive.unwrap();
    let latest = Window::Latest { limit: 1 };
    assert!(archive.messages(&chat, latest).await.unwrap().is_empty());
    assert!(bob.online.modules().borrow().is_none());

    rest.go_on().await;
    in_time(&world, || async { bob.says(&chat).await == ["meanwhile"] }).await;
    bob.shows(Connection::Connected).await;

    // Without a login there is nothing to stop, and a login waits.
    bob.account.log_out(true).await.unwrap();
    rest.stop().await.unwrap();
    world.log_in(&bob.account, BOB).await.unwrap();
    all_rest().await;
    assert!(bob.online.modules().borrow().is_none());
    rest.go_on().await;
    bob.shows(Connection::Connected).await;
}

#[tokio::test]
async fn what_the_server_says_about_itself_is_remembered() {
    let world = World::new();
    world.server.set_info(|info| info.retention.dm_days = Some(5));
    let app = App::of_alice(&world).await;
    let days = |app: &App| {
        let info = app.online.modules().borrow().as_ref()?.server_info.borrow().clone();
        info?.retention.dm_days
    };
    eventually(|| days(&app) == Some(5)).await;

    // It says something else, and this phone asks again an hour later.
    world.server.set_info(|info| info.retention.dm_days = Some(7));
    for _ in 0..130 {
        eventually(|| world.clock.pending_sleeps() == 1).await;
        world.clock.advance(Duration::from_secs(30));
    }
    eventually(|| days(&app) == Some(7)).await;

    let phone = app.close().await;
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    app.shows(Connection::ServerUnreachable).await;
    assert_eq!(days(&app), Some(7));
}
