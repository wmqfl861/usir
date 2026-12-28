// SPDX-License-Identifier: AGPL-3.0-only

//! Two phones side by side, from what the app calls to what their pages show.

use std::time::Duration;

use futures::future::join;
use usir_security::migration::codes;
use usir_types::error::codes as client_codes;
use usir_types::{Clock as _, ErrorKind};

use super::*;
use crate::api::app::{LinkEntry, LinkKind, LinkTarget, SessionPhase, SessionReason, UsirApp};
use crate::api::chats::ChatState;
use crate::api::task::TaskProgress;
use crate::backup::tests::talk;
use crate::session::tests::{Phone, Screen, World, state};

const ALICE: &str = "alice@mail.test";
const BOB: &str = "bob@mail.test";
const TENTH: Duration = Duration::from_millis(100);

impl Phone {
    /// The user scans `link` on the page for moving to a new phone.
    async fn scans_to_move(&self, link: &str) -> Result<LinkTarget, UsirError> {
        self.opens_link(link, LinkEntry::MigrationScan).await
    }

    async fn opens_link(&self, link: &str, entry: LinkEntry) -> Result<LinkTarget, UsirError> {
        let app = UsirApp {
            core: self.core.clone(),
        };
        app.open_link(link.to_owned(), entry).await
    }

    /// This new phone waits for the old one. Also what its page shows, and
    /// the QR code there.
    async fn shows_a_code(&self) -> (Moving, Screen<MigrationState>, MigrationQrCode) {
        let moving = Moving::receive(&self.core).await.unwrap();
        let mut screen = Screen::of(moving.states());
        let shown = screen.shows(|state| matches!(state, MigrationState::ShowQrCode { .. }));
        let MigrationState::ShowQrCode { code } = shown.await else {
            unreachable!();
        };
        (moving, screen, code)
    }

    /// A new phone of whoever owns `address`.
    async fn new_of(world: &World, address: &str) -> Self {
        let phone = world.phone().await;
        phone.log_in(world, address).await;
        phone
    }
}

/// Waits until `screen` shows the digits of the old phone.
async fn digits_on(screen: &mut Screen<MigrationState>) -> String {
    let shown = screen.shows(|state| matches!(state, MigrationState::ShowNumbers { .. }));
    let MigrationState::ShowNumbers { digits } = shown.await else {
        unreachable!();
    };
    digits
}

#[tokio::test]
async fn an_account_moves_from_phone_to_phone() {
    let world = World::new();
    let [old, bob] = talk(&world).await;
    let user = old.core.user_id();
    let new = Phone::new_of(&world, ALICE).await;
    let (receiving, mut on_new, code) = new.shows_a_code().await;
    let early = receiving.enter_numbers("123456").unwrap_err();
    assert_eq!(early.kind, ErrorKind::InvalidInput);

    let device = new.core.account.state().login.unwrap().device_id;
    assert_eq!(code.device_id, device.as_str());
    assert!(code.expires_at_ms > world.clock.now().as_millis());
    let target = old.scans_to_move(&code.content).await.unwrap();
    assert!(
        target
            == LinkTarget::Migration {
                device_id: code.device_id
            }
    );
    let sending = Moving::send(&old.core, &code.content).await.unwrap();
    let mut on_old = Screen::of(sending.states());
    let digits = digits_on(&mut on_old).await;
    on_new.shows(|state| *state == MigrationState::EnterNumbers).await;
    let wrong = if digits == "000000" { "000001" } else { "000000" };
    assert!(!receiving.enter_numbers(wrong).unwrap());
    let typed = format!(" {} {}", &digits[..3], &digits[3..]);
    assert!(receiving.enter_numbers(&typed).unwrap());
    let both = join(on_old.ends(), on_new.ends());
    let (sent, received) = world.meanwhile(TENTH, both).await;
    assert_eq!(sent, received);
    let Some(MigrationState::Done { report }) = received else {
        panic!("{received:?}");
    };
    assert_eq!((report.conversations, report.messages), (1, 2));
    assert_eq!((report.left_out, report.unsent), (0, 0));

    // The old phone does nothing any more that the new one would not know of.
    let still = old.core.online.with(async |_| Ok(())).await;
    assert_eq!(still.unwrap_err().code, client_codes::CLOSED);
    new.auth.complete_takeover().await.unwrap();
    let gone = Some(SessionReason::DeviceGone);
    let gone = old.hears(state(SessionPhase::ReadOnly, user.as_deref(), gone));
    world.meanwhile(TENTH, gone).await;
    let mut chats = new.list();
    let chats = chats.shows(|list| list.iter().any(|chat| chat.state == ChatState::Active));
    let chat = world.meanwhile(TENTH, chats).await.remove(0);
    bob.send(&chat.chat_id, "Welcome").await;
    let mut list = new.list();
    let news = list.shows(|list| list[0].unread_count == 1);
    world.meanwhile(TENTH, news).await;
}

/// The user stops it on the old phone or on the new one, or leaves the page.
#[tokio::test]
async fn either_phone_can_stop_it() {
    let world = World::new();
    let old = world.phone().await;
    old.chats_as(&world, ALICE).await;
    let new = Phone::new_of(&world, ALICE).await;
    let is_cancelled = |state: Option<MigrationState>| match state {
        Some(MigrationState::Failed { error }) => assert_eq!(error.kind, ErrorKind::Cancelled),
        other => panic!("{other:?}"),
    };

    let (receiving, on_new, _) = new.shows_a_code().await;
    receiving.cancel();
    is_cancelled(on_new.ends().await);

    for on_the_old in [true, false] {
        let (receiving, on_new, code) = new.shows_a_code().await;
        let sending = Moving::send(&old.core, &code.content).await.unwrap();
        let mut on_old = Screen::of(sending.states());
        digits_on(&mut on_old).await;
        match on_the_old {
            true => sending.cancel(),
            false => drop(receiving),
        }
        let ends = join(on_old.ends(), on_new.ends());
        let (his, hers) = world.meanwhile(TENTH, ends).await;
        is_cancelled(his);
        is_cancelled(hers);
    }
}

#[tokio::test]
async fn the_app_hears_why_it_cannot_move() {
    let world = World::new();
    let old = world.phone().await;
    old.chats_as(&world, ALICE).await;
    let nobody = world.phone().await;
    for phone in [&old, &nobody] {
        let refused = Moving::receive(&phone.core).await.err().unwrap();
        assert_eq!(refused.kind, ErrorKind::InvalidInput);
    }

    let new = Phone::new_of(&world, ALICE).await;
    let (_receiving, _on_new, code) = new.shows_a_code().await;
    let elsewhere = old.opens_link(&code.content, LinkEntry::Scan).await.unwrap();
    assert!(
        elsewhere
            == LinkTarget::NotHere {
                kind: LinkKind::Migration
            }
    );
    let refused = nobody.scans_to_move(&code.content).await.err().unwrap();
    assert_eq!(refused.code, client_codes::NO_SESSION);

    let bob = world.phone().await;
    bob.chats_as(&world, BOB).await;
    let bobs_new = Phone::new_of(&world, BOB).await;
    let (_receiving, _on_new, of_bob) = bobs_new.shows_a_code().await;
    let refused = [
        old.scans_to_move(&of_bob.content).await.map(drop),
        Moving::send(&old.core, &of_bob.content).await.map(drop),
    ];
    for result in refused {
        assert_eq!(result.unwrap_err().code, codes::OTHER_PHONE);
    }
    let profile = Moving::send(&old.core, &bob.link().await).await.err().unwrap();
    assert_eq!(profile.kind, ErrorKind::InvalidInput);
}

#[test]
fn the_app_shows_how_far_it_is() {
    for (stage, name) in [
        (migration::Stage::Keys, "keys"),
        (migration::Stage::Messages, "messages"),
        (migration::Stage::Files, "files"),
    ] {
        let under_way = State::Transferring {
            done: 5,
            total: Some(7),
            stage,
        };
        let progress = TaskProgress {
            done: 5,
            total: Some(7),
            stage: name.to_owned(),
        };
        assert_eq!(
            MigrationState::from(under_way),
            MigrationState::Transferring { progress }
        );
    }
    assert_eq!(MigrationState::from(State::Connecting), MigrationState::Connecting);
}
