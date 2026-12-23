// SPDX-License-Identifier: AGPL-3.0-only

//! The phone is gone, and a new one gets back what the server keeps, with
//! nothing but what the user has put aside: the recovery key, the recovery
//! password, or the mnemonic of a key identity. Each time the new phone gets
//!
//! - the encryption identity, so that others take it for one of the account's;
//! - the room keys, and so the messages that the server still has;
//! - the record key, and so what the old phone noted in the account data of a
//!   direct chat about who is at the other end.
//!
//! What only the old phone knew is gone with it: whom the user had verified
//! in person.

use usir_types::crypto::RecoveryPassphrase;
use usir_types::matrix::{EventEncryption, codes as matrix_codes};
use usir_types::{EventId, MasterKey};

use super::chat::Chat;
use super::*;

/// Where a phone notes who is at the other end of a direct chat.
const PEER_RECORD: &str = "org.usir.dm.peer";
/// How many events of a room the new phone asks for at a time.
const PAGE: usize = 5;

#[test]
fn a_regular_account_comes_back_with_its_recovery_key() {
    usir_testkit::block_on(async {
        let world = World::new();
        let old = world.regular(&world.first).await;
        let recovery = set_up(&old).await;
        let mut chat = Chat::begin(&world, &old).await;
        old.matrix.reset_key_backup(&recovery).await.expect("a key backup");
        let left = Left::by(old, &chat).await;

        let new = world.device_of(&world.first, &left.user).await;
        left.comes_back(&new, &mut chat, &recovery).await;
    });
}

/// The user has put a password in the place of the recovery key, which opens
/// nothing from then on.
#[test]
fn a_regular_account_comes_back_with_its_new_recovery_password() {
    usir_testkit::block_on(async {
        let world = World::new();
        let old = world.regular(&world.first).await;
        let recovery_key = set_up(&old).await;
        let mut chat = Chat::begin(&world, &old).await;
        old.matrix.reset_key_backup(&recovery_key).await.expect("a key backup");
        let password = RecoveryPassphrase::new("correct horse battery staple".to_owned());
        let recovery = RecoverySecret::Passphrase(password.expect("long enough"));
        let changed = old.matrix.change_recovery_secret(&recovery_key, &recovery);
        changed.await.expect("a password in the place of the key");
        let left = Left::by(old, &chat).await;

        let new = world.device_of(&world.first, &left.user).await;
        let refused = new.matrix.recover(&recovery_key).await;
        let refused = refused.expect_err("the recovery key from before");
        assert_eq!(refused.code, matrix_codes::RECOVERY_SECRET_WRONG);
        left.comes_back(&new, &mut chat, &recovery).await;
    });
}

/// The mnemonic makes the key that logs in, and what opens the rest.
#[test]
fn a_key_identity_comes_back_with_its_mnemonic() {
    usir_testkit::block_on(async {
        let world = World::new();
        let server = world.server_name(&world.first).await;
        let old = world.phone(&world.first).await;
        let created = old.identity.create_key_identity(&server, MnemonicLanguage::English);
        let created = created.await.expect("create a key identity");
        old.log_in(&world.key_login(&old, true).await).await;
        old.matrix.bootstrap_cross_signing().await.expect("cross-signing");
        old.identity.publish_declaration().await.expect("publish");
        old.identity.set_up_record_key(None).await.expect("a record key");
        let of_seed = old.identity.recovery_secret().await.expect("what the seed makes");
        let mut chat = Chat::begin(&world, &old).await;
        old.matrix.reset_key_backup(&of_seed).await.expect("a key backup");
        let left = Left::by(old, &chat).await;

        let new = world.phone(&world.first).await;
        let restored = new.identity.restore_key_identity(created.mnemonic.expose(), &server);
        assert_eq!(restored.await.expect("restore from the mnemonic").user_id, left.user);
        new.log_in(&world.key_login(&new, false).await).await;
        new.post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 })).await;
        let of_seed = new.identity.recovery_secret().await.expect("what the seed makes");
        left.comes_back(&new, &mut chat, &of_seed).await;
    });
}

/// The encryption of a regular account as the app sets it up. Gives the
/// recovery key.
async fn set_up(phone: &Phone) -> RecoverySecret {
    phone.matrix.bootstrap_cross_signing().await.expect("cross-signing");
    let recovery = RecoverySecret::Key(phone.matrix.generate_recovery_key().expect("a recovery key"));
    phone.matrix.enable_recovery(&recovery).await.expect("secret storage");
    let record_key = phone.identity.set_up_record_key(Some(&recovery));
    record_key.await.expect("a record key");
    recovery
}

/// What a phone that is gone has left on the server.
struct Left {
    user: UserId,
    master_key: MasterKey,
    /// What it noted about who is at the other end of the chat.
    peer: Value,
}

impl Left {
    /// `old` puts its room keys into the key backup, notes who is at the other
    /// end of `chat`, and is gone.
    async fn by(old: Phone, chat: &Chat) -> Self {
        // Its own room key, and that of Bob.
        old.until("the key backup", async || old.room_keys_backed_up().await == 2)
            .await;
        let peer = json!({ "v": 1, "room_id": chat.room, "peer": chat.bob.id(), "peer_master_key": chat.of_bob });
        let sealed = old.identity.seal(CTX, &chat.room, &peer).await.expect("seal");
        let noted = old.matrix.set_room_account_data(&chat.room, PEER_RECORD, sealed).await;
        noted.expect("note who it is");
        Self {
            user: old.id(),
            master_key: old.own().await.master_key.expect("a master key"),
            peer,
        }
    }

    /// `new` has just logged in, and the user gives it `recovery`.
    async fn comes_back(&self, new: &Phone, chat: &mut Chat, recovery: &RecoverySecret) {
        let first_sync = new.sync().await;
        for (event, _) in &chat.said {
            let got = new.matrix.event(&chat.room, event).await.expect("fetch a message");
            assert_eq!(got.encryption, EventEncryption::UnableToDecrypt);
        }

        let outcome = new.matrix.recover(recovery).await.expect("recover");
        assert_eq!(outcome, RecoveryOutcome::Complete);
        let own = new.own().await;
        assert!(own.has_private_keys && own.device_signed, "{own:?}");
        assert_eq!(own.master_key.as_ref(), Some(&self.master_key));

        let restored = new.matrix.restore_room_keys_from_backup().await;
        assert_eq!(restored.expect("restore"), 2);
        let said: Vec<_> = chat.said.iter().map(|(event, _)| event.clone()).collect();
        let mut read_back = new.reads_back(&chat.room, first_sync).await;
        read_back.retain(|event| said.contains(event));
        assert_eq!(read_back, said, "everything is found once, in its order");
        for (event, body) in &chat.said {
            new.reads(&chat.room, event, body).await;
        }

        // The phone of a key identity reads the record key when it needs it;
        // for the others that is now, when the user has typed what opens it.
        if new.identity.own_key_identity().await.expect("look").is_none() {
            let received = new.identity.receive_record_key(recovery).await;
            received.expect("the record key");
        }
        let sealed = new.matrix.room_account_data(&chat.room, PEER_RECORD).await;
        let sealed = sealed
            .expect("read the account data")
            .expect("the note of the old phone");
        let opened = new.identity.unseal(CTX, &chat.room, &sealed).await.expect("unseal");
        assert_eq!(opened, Unsealed::Record(self.peer.clone()));

        let check = new.identity.check_contact(&chat.bob.id()).await.expect("check");
        assert!(!check.verified_in_person, "only the old phone knew: {check:?}");
        chat.goes_on(new).await;
    }
}

impl Phone {
    /// How many room keys the server's current key backup holds.
    async fn room_keys_backed_up(&self) -> u64 {
        let token = self.matrix.session().expect("logged in").access_token;
        let version = self.server.get_json("/_matrix/client/v3/room_keys/version", &token);
        let version = version.await.expect("the key backup");
        version["count"].as_u64().expect("a count")
    }

    /// The events of `room` from its beginning: what the first sync brought,
    /// and page by page what it left out.
    async fn reads_back(&self, room: &RoomId, first_sync: Vec<SyncItem>) -> Vec<EventId> {
        let (mut events, mut missing) = (Vec::new(), None);
        for item in first_sync {
            match item {
                SyncItem::Timeline(event) if event.room_id == *room => events.push(event.event_id),
                SyncItem::Gap { room_id, gap, .. } if room_id == *room => missing = Some(gap),
                _ => {}
            }
        }
        assert!(missing.is_some(), "the first sync leaves the beginning out");
        while let Some(gap) = missing {
            let page = self.matrix.fill_gap(room, &gap, PAGE).await.expect("the page before");
            events.splice(0..0, page.events.into_iter().map(|event| event.event_id));
            missing = page.left;
        }
        events
    }
}
