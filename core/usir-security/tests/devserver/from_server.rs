// SPDX-License-Identifier: AGPL-3.0-only

//! A new phone gets back what the server keeps, with nothing but what the
//! user has put aside: the recovery key, the recovery password, or the
//! mnemonic of a key identity. Or the old phone is still there and verifies
//! it. Each time the new phone gets
//!
//! - the encryption identity, so that others take it for one of the account's;
//! - the room keys, and so the messages that the server still has;
//! - the record key, and so what the old phone noted in the account data of a
//!   direct chat about who is at the other end.
//!
//! What only the old phone knew is gone with it: whom the user had verified
//! in person.

use std::pin::pin;

use futures::StreamExt as _;
use futures::future::{Either, join, select};
use usir_types::identity::codes;
use usir_types::matrix::{EventEncryption, codes as matrix_codes};
use usir_types::verification::{DeviceVerification, Emoji, VerificationState};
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
        let recovery_key = protected(&old).await;
        let mut chat = Chat::begin(&world, &old).await;
        let left = Left::by(old, &chat).await;

        let new = world.device_of(&world.first, &left.user).await;
        left.comes_back_with(&recovery_key, &new, &mut chat).await;
    });
}

/// The user has put a password in the place of the recovery key, which opens
/// nothing from then on.
#[test]
fn a_regular_account_comes_back_with_its_new_recovery_password() {
    usir_testkit::block_on(async {
        let world = World::new();
        let old = world.regular(&world.first).await;
        let recovery_key = protected(&old).await;
        let mut chat = Chat::begin(&world, &old).await;
        let password = "correct horse battery staple";
        let changed = old.identity.set_recovery(password).await;
        changed.expect("a password in the place of the key");
        let left = Left::by(old, &chat).await;

        let new = world.device_of(&world.first, &left.user).await;
        let refused = new.identity.restore_keys(Some(&recovery_key)).await;
        let refused = refused.expect_err("the recovery key from before");
        assert_eq!(refused.code, matrix_codes::RECOVERY_SECRET_WRONG);
        left.comes_back_with(password, &new, &mut chat).await;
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
        old.sync().await;
        assert_eq!(old.identity.set_up().await.expect("set up"), SetUp::Ready);
        let mut chat = Chat::begin(&world, &old).await;
        let left = Left::by(old, &chat).await;

        let new = world.phone(&world.first).await;
        let restored = new.identity.restore_key_identity(created.mnemonic.expose(), &server);
        assert_eq!(restored.await.expect("restore from the mnemonic").user_id, left.user);
        new.log_in(&world.key_login(&new, false).await).await;
        let first_sync = left.first_sync(&new, &chat).await;
        // The user sees it happen, before the new phone has the account.
        let restored = new.identity.restore_keys(None).await.expect("the identity");
        assert_eq!(restored, RecoveryOutcome::Complete);
        let room_keys = new.identity.restore_room_keys().await;
        assert_eq!(room_keys.expect("the room keys"), Some(2));
        new.post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 })).await;
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::Ready);
        left.is_back(&new, first_sync, &mut chat).await;
    });
}

/// The user has nothing at hand but the old phone, on which they are still
/// logged in. That one knows the recovery key of before again, which is no
/// longer on the server, and so does the new one from then on.
#[test]
fn a_regular_account_comes_back_with_its_old_phone() {
    usir_testkit::block_on(async {
        let world = World::new();
        let old = world.regular(&world.first).await;
        let recovery_key = protected(&old).await;
        let changed = old.identity.set_recovery("correct horse battery staple").await;
        changed.expect("a password in the place of the key");
        let mut chat = Chat::begin(&world, &old).await;
        let left = Left::of(&old, &chat).await;

        let new = world.device_of(&world.first, &left.user).await;
        let first_sync = left.first_sync(&new, &chat).await;
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::NotHeld);
        verify(&new, &old).await;
        let refused = new.identity.start_reset(Some(&recovery_key)).await;
        let refused = refused.expect_err("a recovery key that the account has had");
        assert_eq!(refused.code, codes::RECOVERY_SECRET_REUSED);
        let restored = new.identity.restore_keys(None).await.expect("the identity");
        assert_eq!(restored, RecoveryOutcome::Complete);
        // The old phone may have sent some by itself.
        let room_keys = new.identity.restore_room_keys().await.expect("the room keys");
        assert!(room_keys.is_some_and(|came| came <= 2), "{room_keys:?}");
        drop(old);
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::Ready);
        left.is_back(&new, first_sync, &mut chat).await;
    });
}

/// The user holds both phones, and says on each that they show the same
/// emoji.
pub(super) async fn verify(new: &Phone, old: &Phone) {
    verify_until(new, old, async || false).await;
}

/// The same. It is over when both phones say so, or once `is_enough`: the old
/// one may have no record key to give, and the new one waits a minute for it.
pub(super) async fn verify_until(new: &Phone, old: &Phone, is_enough: impl AsyncFn() -> bool) {
    // A phone syncs all the time, so it has heard of a new one by the time
    // that the user opens the page there.
    old.sync().await;
    let on_new = new.identity.request_verification().await.expect("ask the old phone");
    let requests = async || old.matrix.verification_requests().next().await.expect("the requests");
    both_until(new, old, "the request", async || !requests().await.is_empty()).await;
    let request = requests().await.remove(0);
    assert_eq!(request.device_id, new.matrix.session().expect("logged in").device_id);
    let on_old = old.identity.accept_verification(&request.id).await.expect("accept it");

    let shown = pin!(join(says_the_same(&*on_new), says_the_same(&*on_old)));
    let syncs = pin!(both_until(new, old, "the keys", is_enough));
    if let Either::Left(((on_new, on_old), _)) = select(shown, syncs).await {
        assert_eq!(on_new, on_old);
    }
}

/// Both phones sync until `done`.
async fn both_until(new: &Phone, old: &Phone, what: &str, done: impl AsyncFn() -> bool) {
    let deadline = DevClock.now().saturating_add(STEP);
    while !done().await {
        assert!(DevClock.now() < deadline, "waited {STEP:?} for {what}");
        join(new.sync(), old.sync()).await;
    }
}

/// Gives the emoji that a phone shows, once it is done.
async fn says_the_same(phone: &dyn DeviceVerification) -> Emoji {
    let mut shown = None;
    let mut states = phone.states();
    while let Some(state) = states.next().await {
        if let VerificationState::Compare(emoji) = state {
            shown = Some(emoji);
            phone.confirm(true).await.expect("they are the same");
        }
    }
    assert_eq!(phone.state(), VerificationState::Done);
    shown.expect("seven emoji")
}

/// The encryption of a regular account as the app sets it up once the user
/// has a recovery key, which this gives.
pub(super) async fn protected(phone: &Phone) -> String {
    phone.sync().await;
    assert_eq!(phone.identity.set_up().await.expect("set up"), SetUp::Ready);
    let key = phone.matrix.generate_recovery_key().expect("a recovery key");
    let set = phone.identity.set_recovery(key.expose()).await;
    set.expect("everything under the recovery key");
    key.expose().to_owned()
}

/// What a phone has left on the server.
pub(super) struct Left {
    pub(super) user: UserId,
    pub(super) master_key: MasterKey,
    /// What it noted about who is at the other end of the chat.
    peer: Value,
}

impl Left {
    /// The same as [`Self::of`], and `old` is gone.
    pub(super) async fn by(old: Phone, chat: &Chat) -> Self {
        Self::of(&old, chat).await
    }

    /// `old` puts its room keys into the key backup, and notes who is at the
    /// other end of `chat`.
    pub(super) async fn of(old: &Phone, chat: &Chat) -> Self {
        old.until("the key backup", async || {
            old.room_keys_backed_up().await == chat.room_keys
        })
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

    /// `new` has just logged in to a regular account, and waits until the user
    /// types `secret`.
    pub(super) async fn comes_back_with(&self, secret: &str, new: &Phone, chat: &mut Chat) {
        let first_sync = self.first_sync(new, chat).await;
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::NotHeld);
        let restored = new.identity.restore_keys(Some(secret)).await.expect("the identity");
        assert_eq!(restored, RecoveryOutcome::Complete);
        let room_keys = new.identity.restore_room_keys().await;
        assert_eq!(room_keys.expect("the room keys"), Some(2));
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::Ready);
        self.is_back(new, first_sync, chat).await;
    }

    /// The first sync of `new`, which has just logged in and reads nothing of
    /// `chat` yet.
    pub(super) async fn first_sync(&self, new: &Phone, chat: &Chat) -> Vec<SyncItem> {
        let first_sync = new.sync().await;
        for (event, _) in &chat.said {
            let got = new.matrix.event(&chat.room, event).await.expect("fetch a message");
            assert_eq!(got.encryption, EventEncryption::UnableToDecrypt);
        }
        first_sync
    }

    /// `new` has everything that the server keeps, and `chat` goes on there.
    pub(super) async fn is_back(&self, new: &Phone, first_sync: Vec<SyncItem>, chat: &mut Chat) {
        let own = new.own().await;
        assert!(own.has_private_keys && own.device_signed, "{own:?}");
        assert_eq!(own.master_key.as_ref(), Some(&self.master_key));
        let said: Vec<_> = chat.said.iter().map(|(event, _)| event.clone()).collect();
        let mut read_back = new.reads_back(&chat.room, first_sync).await;
        read_back.retain(|event| said.contains(event));
        assert_eq!(read_back, said, "everything is found once, in its order");
        for (event, body) in &chat.said {
            new.reads(&chat.room, event, body).await;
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
        self.key_backup().await["count"].as_u64().expect("a count")
    }

    /// The server's current key backup: its `version` and more.
    pub(super) async fn key_backup(&self) -> Value {
        let token = self.matrix.session().expect("logged in").access_token;
        let version = self.server.get_json("/_matrix/client/v3/room_keys/version", &token);
        version.await.expect("the key backup")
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
