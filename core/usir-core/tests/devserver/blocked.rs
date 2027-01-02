// SPDX-License-Identifier: AGPL-3.0-only

//! Whom a user blocks, with whole apps: the server of the account knows it and
//! gives the account nothing of what they write, and so does the next phone,
//! which has nothing but what the server gives it. Once the user unblocks
//! them, what they wrote meanwhile comes. What can go wrong there is tested
//! with fakes (`usir-dm/tests/engine/ignoring.rs`).

use usir_core::online::Connection;
use usir_types::{ConversationId, NetworkState};

use super::account::Phone;
use super::apps::{eventually, run};
use super::online::App;
use super::operator::{comes_back, messages_of, room_of};
use super::restoring::{PASSWORD, app_of, has_backed_up, log_out};
use super::*;

impl App {
    /// The user blocks `other`, or does not any more, and `server`, that of
    /// the account, hears of it.
    async fn blocks(&self, server: &SynapseHarness, other: &UserId, is_blocked: bool) {
        let done = self.online.with(|modules| async move {
            match is_blocked {
                true => modules.chats.block(other.clone(), None, true).await,
                false => modules.chats.unblock(other.clone()).await,
            }
        });
        done.await.unwrap();
        let (me, token) = (self.user(), self.token());
        let path = format!("/_matrix/client/v3/user/{me}/account_data/m.ignored_user_list");
        eventually("the server does not know whom the user blocks", async || {
            let list = server.dev.get_json(&path, &token).await;
            let is_on_it = list.is_ok_and(|list| list["ignored_users"].get(other.as_str()).is_some());
            is_on_it == is_blocked
        })
        .await;
    }

    /// Sends `body` by way of the servers, and waits until `server`, that of
    /// the account, has so many messages of this account in the chat.
    async fn leaves_on(&self, server: &SynapseHarness, chat: &ConversationId, body: &str, so_many: usize) {
        self.send(chat, body).await;
        let (me, token, room) = (self.user(), self.token(), room_of(chat));
        let has = async || messages_of(server, &token, &room, &me).await.len() == so_many;
        eventually("the server does not have the message", has).await;
    }
}

#[test]
fn the_next_phone_knows_whom_the_user_blocks() {
    run(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let person = second.new_person();
        let (alices, old_phone, new_phone) = (Phone::new(&first), Phone::new(&second), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            app_of(&old_phone, &second, &person)
        );
        bob.has_set_up().await;
        bob.online.set_recovery(PASSWORD).await.unwrap();
        let chat = &alice.start_chat(&bob).await;
        let (her, room) = (alice.user(), room_of(chat));
        bob.host.set_network(NetworkState::Offline);
        bob.shows(Connection::NoNetwork).await;
        alice.leaves_on(&first, chat, "one", 1).await;
        bob.host.set_network(NetworkState::Wifi);
        bob.says(chat, &["It is me", "one"]).await;
        has_backed_up(&second, &bob.token()).await;

        bob.blocks(&second, &her, true).await;
        alice.leaves_on(&first, chat, "two", 2).await;
        alice.close().await;
        assert!(messages_of(&second, &bob.token(), &room, &her).await.is_empty());
        log_out(&bob).await;
        drop(bob);

        let bob = comes_back(&new_phone, &second, &person).await;
        bob.shows_chat(chat, |view| view.blocked).await;
        bob.says(chat, &[]).await;
        bob.blocks(&second, &her, false).await;
        // The note of a request is not on the server.
        bob.says(chat, &["one", "two"]).await;
        bob.shows_chat(chat, |view| !view.blocked && view.alerts.is_empty())
            .await;
        let alice = App::open(&alices).await;
        bob.send(chat, "three").await;
        alice.says(chat, &["It is me", "one", "two", "three"]).await;
    });
}
