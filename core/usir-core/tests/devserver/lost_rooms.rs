// SPDX-License-Identifier: AGPL-3.0-only

//! A server loses the room of a direct chat, as one does that goes back to a
//! backup from before the chat (#969), and tells nobody. With whole apps: the
//! one of the account comes back into the room by way of the peer's server,
//! when its user writes and also by itself. What else can go wrong there is
//! tested with fakes (`usir-dm/tests/engine/lost.rs`).

use usir_core::online::Connection;
use usir_dm::engine::ChatState;
use usir_types::{ConversationId, NetworkState};

use super::account::Phone;
use super::apps::{eventually, run};
use super::online::App;
use super::operator::room_of;
use super::*;

impl App {
    /// Whether `server`, that of the account, has it in the room of `chat`.
    async fn is_in_room_of(&self, server: &SynapseHarness, chat: &ConversationId) -> bool {
        let token = self.token();
        let list = server.dev.get_json("/_matrix/client/v3/joined_rooms", &token).await;
        let rooms: Vec<RoomId> = serde_json::from_value(list.unwrap()["joined_rooms"].take()).unwrap();
        rooms.contains(&room_of(chat))
    }
}

/// `server` has nothing of the room of `chat` any more, in which `app` is.
async fn loses(server: &SynapseHarness, app: &App, chat: &ConversationId) {
    server.dev.delete_room(&room_of(chat), &app.token()).await.unwrap();
    assert!(!app.is_in_room_of(server, chat).await);
}

#[test]
fn a_chat_goes_on_whose_room_the_server_has_lost() {
    run(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let chat = &alice.start_chat(&bob).await;
        alice.send(chat, "one").await;
        bob.says(chat, &["It is me", "one"]).await;

        // Whatever the two write now has to go through the servers.
        bob.host.set_network(NetworkState::Offline);
        bob.shows(Connection::NoNetwork).await;
        loses(&first, &alice, chat).await;
        alice.send(chat, "two").await;
        let is_back = async || alice.is_in_room_of(&first, chat).await;
        eventually("writing does not bring her back", is_back).await;
        bob.host.set_network(NetworkState::Wifi);
        bob.says(chat, &["It is me", "one", "two"]).await;

        // Soon after its start the app compares its rooms with the server's.
        loses(&first, &alice, chat).await;
        alice.close().await;
        let alice = App::open(&alices).await;
        let is_back = async || alice.is_in_room_of(&first, chat).await;
        eventually("her app does not come back by itself", is_back).await;
        bob.send(chat, "three").await;
        alice.says(chat, &["It is me", "one", "two", "three"]).await;
        for app in [&alice, &bob] {
            app.shows_chat(chat, |view| view.state == ChatState::Active && view.alerts.is_empty())
                .await;
        }
    });
}
