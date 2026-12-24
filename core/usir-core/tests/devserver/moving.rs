// SPDX-License-Identifier: AGPL-3.0-only

//! An account goes from the old phone to the new one, face to face: whole
//! apps, and between them a connection over a network interface of this
//! machine. What the two say to each other is tested with real devices in
//! `usir-security/tests/devserver/moving.rs`, and what can go wrong with
//! fakes (`src/online/tests/moving.rs`); here is that the new phone goes on
//! for the old one, and that the server tells the old one when it does and
//! when it does not.
//!
//! This machine needs an interface with a private address, as every one that
//! runs the development environment has.

use futures::StreamExt;
use usir_community::Role;
use usir_core::account::{Phase, Reason};
use usir_core::online::Connection;
use usir_p2p::local::{LanConnector, LanTimeouts};
use usir_security::backup::import::Imported;
use usir_security::links::{Link, MigrationCode, Site};
use usir_security::migration::State;
use usir_security::stored_key::StoredKey;
use usir_testkit::block_on;
use usir_types::RoomId;

use super::account::{Phone, stands};
use super::apps::eventually;
use super::channels::numbered;
use super::keys::{logins, new_key};
use super::online::{App, becomes};
use super::restoring::app_of;
use super::*;

impl App {
    /// Makes a community and writes "one" in its channel.
    async fn has_a_community(&self) -> (CommunityRef, RoomId) {
        let community = self.create_community(JoinMode::Approval).await;
        self.has_community(&community, Role::Owner).await;
        let room = self.general(&community).await;
        self.writes(&room, numbered("one", 1)).await;
        self.comes_to(&room, &["one"], 0).await;
        (community, room)
    }

    /// Waits until this phone knows that `new` belongs to its user, and so
    /// sends it the keys of its messages.
    async fn trusts(&self, new: &Self) {
        let (user, device) = (new.user(), new.account.state().login.unwrap().device_id);
        let trusts = async || {
            let devices = self.matrix().devices(&user).await.unwrap();
            let mut of_user = devices.iter().filter(|known| known.signed_by.is_some());
            of_user.any(|known| known.device_id == device)
        };
        eventually("nobody hears of the new phone", trusts).await;
    }

    /// Waits until the account has gone to another phone.
    async fn is_out(&self) {
        becomes("the old phone goes on", self.account.states(), |state| {
            stands(state) == (Phase::ReadOnly, Some(Reason::DeviceGone))
        })
        .await;
    }
}

/// The user holds both phones, scans the code of the new one with the old one,
/// and types the digits of the old one on the new one. Gives what came over,
/// and whether there were digits.
async fn face_to_face(old: &App, new: &App) -> (Imported, bool) {
    let nearby = || {
        let clock = Arc::new(SystemClock);
        Arc::new(LanConnector::new(clock, Arc::new(OsRng), LanTimeouts::default()))
    };
    let receiving = new.online.receive_from_old_phone(nearby()).await.unwrap();
    let mut on_new = receiving.states();
    let code = scan(on_new.next().await);
    old.online.check_new_phone(&code).await.unwrap();
    let sending = old.online.send_to_new_phone(nearby(), code).await.unwrap();
    let mut on_old = sending.states();
    let mut had_digits = false;
    let sent = loop {
        match on_old.next().await.expect("the end") {
            State::ShowDigits { digits } => {
                had_digits = true;
                while on_new.next().await.expect("the question") != State::EnterDigits {}
                assert!(receiving.enter_digits(&digits).unwrap());
            }
            State::Done { imported } => break imported,
            State::Failed { error } => panic!("the old phone: {error}"),
            _ => {}
        }
    };
    let received = on_new.collect::<Vec<_>>().await.pop();
    assert_eq!(received, Some(State::Done { imported: sent }));
    (sent, had_digits)
}

/// What the old phone sees on the new one.
fn scan(shown: Option<State>) -> MigrationCode {
    let Some(State::ShowCode { link, .. }) = shown else {
        panic!("no QR code: {shown:?}");
    };
    match Site::OFFICIAL.parse(&link) {
        Ok(Link::Migration(code)) => code,
        other => panic!("not a QR code for moving: {other:?}"),
    }
}

/// The new phone has only logged in. What the old one had is all there, and
/// what others say from now on reaches the new one alone.
#[test]
fn a_regular_account_goes_on_where_the_old_phone_stopped() {
    block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let person = first.new_person();
        let (old_phone, new_phone, bobs) = (Phone::new(&first), Phone::new(&first), Phone::new(&second));
        let (old, bob) = tokio::join!(app_of(&old_phone, &first, &person), App::of_new_account(&bobs, &second));
        old.has_set_up().await;
        let chat = old.start_chat(&bob).await;
        old.send(&chat, "one").await;
        bob.says(&chat, &["It is me", "one"]).await;
        bob.send(&chat, "two").await;
        old.says(&chat, &["It is me", "one", "two"]).await;
        let (community, room) = old.has_a_community().await;

        let new = app_of(&new_phone, &first, &person).await;
        assert_eq!(stands(&new.account.state()).0, Phase::TakeoverPending);
        let (imported, had_digits) = face_to_face(&old, &new).await;
        assert!(had_digits, "only the user can say that this is the old phone");
        assert_eq!((imported.left_out, imported.unsent), (0, 0), "{imported:?}");
        new.says(&chat, &["It is me", "one", "two"]).await;
        new.comes_to(&room, &["one"], 0).await;

        bob.trusts(&new).await;
        bob.send(&chat, "three").await;
        new.account.complete_takeover().await.unwrap();
        old.is_out().await;
        old.says(&chat, &["It is me", "one", "two"]).await;
        new.says(&chat, &["It is me", "one", "two", "three"]).await;
        new.has_set_up().await;
        new.is_active(&chat).await;
        new.send(&chat, "four").await;
        bob.says(&chat, &["It is me", "one", "two", "three", "four"]).await;
        new.has_community(&community, Role::Owner).await;
        new.writes(&room, numbered("two", 2)).await;
        new.comes_to(&room, &["one", "two"], 0).await;
    });
}

/// Both phones have the 12 words, so there is nothing to type. The first time
/// the user changes their mind once everything is on the new one.
#[test]
fn a_key_identity_goes_on_where_the_user_wants_it() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = App::open(&old_phone).await;
        let file = old_phone.dir.path().join("key.usir");
        let (_, words) = new_key(&old.account, &name, file).await;
        logins(&old.account, &server).register_key(None).await.unwrap();
        old.has_set_up().await;
        let (community, room) = old.has_a_community().await;

        let new = App::open(&new_phone).await;
        let on_new = logins(&new.account, &server);
        let key = || StoredKey::from_mnemonic(&words, &name).unwrap();
        on_new.log_in_with_key(key()).await.unwrap();
        let (imported, had_digits) = face_to_face(&old, &new).await;
        assert!(!had_digits, "the phones know each other");
        assert_eq!((imported.left_out, imported.unsent), (0, 0), "{imported:?}");
        old.shows(Connection::Connecting).await;
        new.account.log_out(false).await.unwrap();
        old.shows(Connection::Connected).await;
        assert_eq!(stands(&old.account.state()), (Phase::SignedIn, None));

        on_new.log_in_with_key(key()).await.unwrap();
        assert_eq!(face_to_face(&old, &new).await, (imported, false));
        new.account.complete_takeover().await.unwrap();
        old.is_out().await;
        new.has_set_up().await;
        new.has_community(&community, Role::Owner).await;
        new.comes_to(&room, &["one"], 0).await;
    });
}
