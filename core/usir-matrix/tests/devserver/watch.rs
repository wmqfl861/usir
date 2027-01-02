// SPDX-License-Identifier: AGPL-3.0-only

//! `MatrixWatch` on a real server: what a phone hears of that keeps a
//! connection of its own, what it sleeps through, and that the app of the
//! same device loses nothing by it.

use usir_matrix::MatrixWatch;
use usir_types::push::{Arrived, PushRule, PushRuleKind, Watch};

use super::*;

/// The time of a question in the app.
const LIMIT: Duration = Duration::from_secs(270);
/// Within this the server tells of what should wake the phone.
const SOON: Duration = Duration::from_secs(20);
/// When it says nothing for as long as this, it does not wake it.
const QUIET: Duration = Duration::from_secs(2);

/// The phone of an account whose app is closed.
struct Phone {
    watch: MatrixWatch,
    /// The newest that it has heard of.
    last: Arrived,
}

impl Phone {
    /// Of `account`, which has been told of something before.
    async fn of(harness: &SynapseHarness, account: &TestAccount) -> Self {
        let session = account.matrix.session().expect("a session");
        let mut watch = MatrixWatch::new(&harness.homeserver_of(&account.user_id), &session);
        let first = timeout(&DevClock, SOON, watch.wait(LIMIT)).await;
        first.expect("the first answer comes at once").expect("an answer");
        let newest = watch.arrived(None).await.expect("the list");
        let [last] = <[Arrived; 1]>::try_from(newest).expect("the newest only");
        Self { watch, last }
    }

    /// Asks until something has arrived: where, and which event.
    async fn hears(&mut self) -> Vec<(RoomId, EventId)> {
        let asking = async {
            loop {
                self.watch.wait(LIMIT).await.expect("an answer");
                let arrived = self.watch.arrived(Some(&self.last)).await.expect("the list");
                if let Some(newest) = arrived.first() {
                    self.last = newest.clone();
                    return arrived;
                }
            }
        };
        let arrived = timeout(&DevClock, SOON, asking).await.expect("hear of it soon");
        arrived
            .into_iter()
            .map(|found| (found.room_id, found.event_id))
            .collect()
    }

    /// Asks until the server has nothing more to say.
    async fn falls_asleep(&mut self) {
        while let Ok(answer) = timeout(&DevClock, QUIET, self.watch.wait(LIMIT)).await {
            answer.expect("an answer");
        }
    }

    async fn sleeps_on(&mut self) -> bool {
        timeout(&DevClock, QUIET, self.watch.wait(LIMIT)).await.is_err()
    }
}

/// Mutes everything in `room`, mentions too.
fn mute(room: &RoomId) -> PushRule {
    PushRule {
        kind: PushRuleKind::Override,
        id: "org.usir.test.mute".to_owned(),
        conditions: vec![json!({ "kind": "event_match", "key": "room_id", "pattern": room })],
        actions: Vec::new(),
    }
}

#[test]
fn a_phone_hears_what_brings_a_notice() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let (alice, bob, room) = shared_encrypted_room(&harness).await;
        let mut phone = Phone::of(&harness, &bob).await;

        // A message, with a room key that the app has not got yet.
        let discarded = alice.crypto.discard_outbound_room_keys().await;
        discarded.expect("a new room key");
        phone.falls_asleep().await;
        let (heard, message) = futures::join!(phone.hears(), send_text(&alice, &room, "hello"));
        assert_eq!(heard, [(room.clone(), message.clone())]);

        // Another room, from the invitation on. Its first message comes
        // without the phone being told of the room by anybody but the server.
        let request = CreateRoom {
            invite: vec![bob.user_id.clone()],
            ..CreateRoom::default()
        };
        let (heard, other) = futures::join!(phone.hears(), alice.matrix.create_room(request));
        let other = other.expect("create the room");
        assert_eq!(heard.len(), 1, "one invitation");
        assert_eq!(heard[0].0, other);
        bob.matrix.join(&other).await.expect("join");
        phone.falls_asleep().await;

        // And one from another server, as somebody asks for a private chat.
        let there = SynapseHarness::on(DevServer::second_from_env());
        let carol = there.new_account().await;
        let request = CreateRoom {
            invite: vec![bob.user_id.clone()],
            ..CreateRoom::default()
        };
        let (heard, from_there) = futures::join!(phone.hears(), carol.matrix.create_room(request));
        assert_eq!(heard.len(), 1, "one invitation from another server");
        assert_eq!(heard[0].0, from_there.expect("create the room"));
        phone.falls_asleep().await;
        let (heard, again) = futures::join!(phone.hears(), send_text(&alice, &room, "again"));
        assert_eq!(heard, [(room.clone(), again.clone())]);

        // Muted from the app: the busy room does not wake the phone, and the
        // other one still does.
        bob.push_rules.set_push_rule(&mute(&room)).await.expect("mute the room");
        phone.falls_asleep().await;
        let unheard = send_text(&alice, &room, "nobody hears this").await;
        assert!(phone.sleeps_on().await, "a muted room wakes the phone");
        let (heard, invitation) = futures::join!(phone.hears(), async {
            let request = CreateRoom {
                invite: vec![bob.user_id.clone()],
                ..CreateRoom::default()
            };
            alice.matrix.create_room(request).await
        });
        assert_eq!(heard.len(), 1, "only the invitation");
        assert_eq!(heard[0].0, invitation.expect("create the room"));

        // The app gets it all, the room keys that waited for it as well.
        let mut missing = vec![message, again, unheard];
        sync_until(&harness, &bob, "the messages", |item| {
            if let SyncItem::Timeline(event) = item
                && matches!(event.encryption, EventEncryption::Decrypted { .. })
            {
                missing.retain(|message| *message != event.event_id);
            }
            missing.is_empty().then_some(())
        })
        .await;
    });
}
