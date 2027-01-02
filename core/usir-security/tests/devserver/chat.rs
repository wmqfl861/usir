// SPDX-License-Identifier: AGPL-3.0-only

//! A direct chat of the account with somebody on the other server, whom the
//! user has verified in person. It goes on when the account is on another
//! phone.

use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, StateEvent};
use usir_types::{EventId, MasterKey};

use super::*;

/// The chat with Bob.
pub(super) struct Chat {
    pub(super) bob: Phone,
    pub(super) of_bob: MasterKey,
    pub(super) room: RoomId,
    /// What was said.
    pub(super) said: Vec<(EventId, &'static str)>,
    /// How many room keys that is encrypted with.
    pub(super) room_keys: u64,
}

impl Chat {
    pub(super) async fn begin(world: &World, old: &Phone) -> Self {
        let bob = world.regular(&world.second).await;
        bob.matrix.bootstrap_cross_signing().await.expect("cross-signing");
        let of_bob = bob.own().await.master_key.expect("a master key");
        let scanned = ScannedIdentity {
            master_key: of_bob.clone(),
            current_key: None,
        };
        let verified = old.identity.verify_in_person(&bob.id(), &scanned).await;
        assert!(verified.expect("scan").verified_in_person);

        let request = CreateRoom {
            invite: vec![bob.id()],
            is_direct: true,
            initial_state: vec![StateEvent::new("org.usir.dm", json!({ "v": 1 }))],
            ..CreateRoom::default()
        };
        let room = old.matrix.create_room(request).await.expect("a direct chat");
        let invited = |item: &SyncItem| matches!(item, SyncItem::Invited { room_id, .. } if *room_id == room);
        bob.hears("the invite", invited).await;
        bob.matrix.join(&room).await.expect("join");
        let of_old = old.own().await.master_key.expect("a master key");
        old.is_with(&room, &bob.id(), &of_bob).await;
        bob.is_with(&room, &old.id(), &of_old).await;
        bob.knows(old).await;

        let mut chat = Self {
            bob,
            of_bob,
            room,
            said: Vec::new(),
            // Its own one, and that of Bob.
            room_keys: 2,
        };
        let event = old.says(&chat.room, "from the old phone").await;
        chat.said.push((event, "from the old phone"));
        chat.bob_says("from bob").await;
        for (event, body) in &chat.said {
            old.reads(&chat.room, event, body).await;
        }
        chat
    }

    pub(super) async fn bob_says(&mut self, body: &'static str) {
        let event = self.bob.says(&self.room, body).await;
        self.said.push((event, body));
    }

    /// Bob writes to the new phone, which nobody but the account's identity
    /// has introduced to him, and gets an answer.
    pub(super) async fn goes_on(&mut self, new: &Phone) {
        self.bob.knows(new).await;
        self.bob_says("to the new phone").await;
        let (event, body) = self.said.last().expect("it was said");
        new.reads(&self.room, event, body).await;
        new.is_with(&self.room, &self.bob.id(), &self.of_bob).await;
        let answer = new.says(&self.room, "from the new phone").await;
        self.bob.reads(&self.room, &answer, "from the new phone").await;
    }
}

impl Phone {
    /// Syncs until something comes that is like `this`.
    pub(super) async fn hears(&self, what: &str, this: impl Fn(&SyncItem) -> bool) {
        let deadline = DevClock.now().saturating_add(STEP);
        while !self.sync().await.iter().any(&this) {
            assert!(DevClock.now() < deadline, "{} waited {STEP:?} for {what}", self.id());
        }
    }

    /// Syncs until this phone sees that the account of `other` vouches for
    /// that phone. Its server may hear of a device before it hears of the
    /// account's keys, and nothing goes to `other` until then.
    async fn knows(&self, other: &Phone) {
        let session = other.matrix.session().expect("logged in");
        let known = async || {
            let devices = self.matrix.devices(&session.user_id).await.expect("the devices");
            devices
                .iter()
                .any(|device| device.device_id == session.device_id && device.signed_by.is_some())
        };
        self.until("the other phone", known).await;
    }

    /// Registers `peer` as the other side of the direct chat `room`, once
    /// this phone knows the room.
    pub(super) async fn is_with(&self, room: &RoomId, peer: &UserId, master_key: &MasterKey) {
        let rule = KeyRule::Direct {
            peer: peer.clone(),
            master_key: master_key.clone(),
        };
        let registered = async || self.matrix.set_key_rule(room, rule.clone()).await.is_ok();
        self.until("the room", registered).await;
    }

    pub(super) async fn says(&self, room: &RoomId, body: &str) -> EventId {
        let content = json!({ "msgtype": "m.text", "body": body });
        let sent = self.matrix.send_message(room, "m.room.message", content).await;
        sent.expect("send a message")
    }

    /// Syncs until this phone reads `event`, which says `body`.
    pub(super) async fn reads(&self, room: &RoomId, event: &EventId, body: &str) {
        let read = async || {
            let got = self.matrix.event(room, event).await;
            got.is_ok_and(|got| {
                matches!(got.encryption, EventEncryption::Decrypted { .. }) && got.content["body"] == body
            })
        };
        self.until(body, read).await;
    }
}
