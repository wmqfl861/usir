// SPDX-License-Identifier: AGPL-3.0-only

//! What a user has muted, with the real server: the push rules that the app
//! sets there keep the pushes away. When it sets which one is tested with
//! fakes (`src/online/tests/quiet.rs`).

use usir_community::Role;
use usir_testkit::block_on;
use usir_testkit::devlogin::PUSH_GATEWAY;
use usir_types::push::{PushRuleKind, Pusher};
use usir_types::{EventId, RoomId};

use super::account::Phone;
use super::apps::eventually;
use super::online::App;
use super::*;

impl App {
    /// Registers for pushes. Gives what the push gateway knows this phone by.
    pub(super) async fn takes_pushes(&self) -> String {
        let login = self.account.state().login.unwrap();
        let pushkey = format!("https://push.usir.test/{}", login.device_id);
        let data = json!({ "url": PUSH_GATEWAY, "format": "event_id_only" });
        let pusher = Pusher {
            app_id: "org.usir.app.test".to_owned(),
            pushkey: pushkey.clone(),
            app_display_name: "U".to_owned(),
            device_display_name: "phone".to_owned(),
            profile_tag: None,
            lang: "en".to_owned(),
            data: data.as_object().unwrap().clone(),
        };
        login.device.pushers.set_pusher(&pusher).await.unwrap();
        pushkey
    }

    /// Waits until the server has a rule of `kind` for `room`, or has none.
    async fn has_rule(&self, kind: PushRuleKind, room: &RoomId, is_there: bool) {
        let rules = self.account.state().login.unwrap().device.push_rules;
        let id = match kind {
            PushRuleKind::Override => format!("org.usir.muted.{room}"),
            _ => room.to_string(),
        };
        eventually("the server does not have the rules", async || {
            rules.push_rule(kind, &id).await.unwrap().is_some() == is_there
        })
        .await;
    }
}

/// Only a message that mentions the user still brings one, and only from an
/// open community, whose messages the server can read.
#[test]
fn what_is_muted_brings_no_push() {
    use PushRuleKind::{Override, Room};

    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let (alices, bobs) = (Phone::new(&server), Phone::new(&server));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &server),
            App::of_new_account(&bobs, &server)
        );
        let chat = alice.start_chat(&bob).await;
        let with_bob = chat.room_of_direct_chat().unwrap();
        let community = alice.create_community(JoinMode::Open).await;
        alice.has_community(&community, Role::Owner).await;
        bob.join(&community).await;
        bob.has_community(&community, Role::Member).await;
        let (space, general) = (&community.space_id, alice.general(&community).await);
        let pushkey = bob.takes_pushes().await;

        let hello = json!({ "msgtype": "m.text", "body": "hello" });
        // Whoever can write in the channel is in it.
        bob.writes(&general, hello.clone()).await;
        let calls_bob = json!({ "msgtype": "m.text", "body": "Bob?", "m.mentions": { "user_ids": [bob.user()] } });
        let mut sent: Vec<(EventId, bool)> = Vec::new();
        let mut write = async |room, content: &Value, brings_push| {
            sent.push((alice.posts(room, content.clone()).await, brings_push));
        };
        write(&with_bob, &hello, true).await;
        write(&general, &hello, true).await;

        bob.online.mute_chat(&chat, true).await.unwrap();
        bob.online.mute_community(space, true).await.unwrap();
        bob.has_rule(Override, &with_bob, true).await;
        bob.has_rule(Room, &general, true).await;
        write(&with_bob, &hello, false).await;
        write(&with_bob, &calls_bob, false).await;
        write(&general, &hello, false).await;
        write(&general, &calls_bob, true).await;

        bob.online.hear_of_mentions(space, false).await.unwrap();
        bob.has_rule(Override, &general, true).await;
        write(&general, &calls_bob, false).await;

        bob.online.mute_community(space, false).await.unwrap();
        bob.online.mute_chat(&chat, false).await.unwrap();
        bob.has_rule(Override, &general, false).await;
        bob.has_rule(Override, &with_bob, false).await;
        write(&general, &hello, true).await;
        write(&with_bob, &hello, true).await;

        // The server sends them in the order of the messages.
        let pushed = async || {
            let signals = server.dev.pushes(&pushkey).await.unwrap();
            let is_pushed = |event: &EventId| signals.iter().any(|signal| signal["event_id"] == event.as_str());
            sent.iter().map(|(event, _)| is_pushed(event)).collect::<Vec<_>>()
        };
        eventually("the last one does not come", async || {
            pushed().await.last() == Some(&true)
        })
        .await;
        let expected: Vec<bool> = sent.iter().map(|(_, brings_push)| *brings_push).collect();
        assert_eq!(pushed().await, expected);
    });
}
