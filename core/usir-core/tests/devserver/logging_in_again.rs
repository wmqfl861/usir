// SPDX-License-Identifier: AGPL-3.0-only

//! The users have to log in again, such as when the operator ends every login
//! (`server/deploy/logout-all.sh`). Each login makes a new device, which gets
//! its keys from what matrix-sdk has stored of the one before, and nobody else
//! hears of it. What can get in between is tested with fakes
//! (`src/online/tests/logging_in_again.rs`).

use std::cell::RefCell;
use std::slice;

use futures::StreamExt;
use usir_community::Role;
use usir_core::account::{Phase, Reason};
use usir_core::online::{Connection, Encryption, Modules};
use usir_security::provider::Concern;
use usir_testkit::devlogin::DevServer;
use usir_types::error::codes::M_UNKNOWN_TOKEN;
use usir_types::{ErrorKind, ErrorParams, MasterKey, UsirError};

use super::account::{Phone, devices_of, stands};
use super::apps::{eventually, run};
use super::channels::text;
use super::keys::logins;
use super::online::App;
use super::reset::log_in;
use super::restoring::app_of;
use super::*;

/// The server takes nothing from `app` any more. It still has the device.
async fn login_ends(app: &App) {
    let device = app.account.state().login.unwrap().device_id;
    let over = UsirError::new(ErrorKind::Unauthorized, M_UNKNOWN_TOKEN, "the login is over");
    let over = over.with_params(ErrorParams {
        soft_logout: Some(true),
        ..ErrorParams::default()
    });
    app.account.refused(&device, &over).await;
    assert_eq!(
        stands(&app.account.state()),
        (Phase::ReadOnly, Some(Reason::LogInAgain))
    );
}

/// The user has logged in again on `phone`, where `app` is open and had the
/// identity `held`.
async fn has_its_keys(app: &App, phone: &Phone, held: &MasterKey) {
    assert_eq!(stands(&app.account.state()), (Phase::SignedIn, None));
    app.shows(Connection::Connected).await;
    app.has_set_up().await;
    let security = app.online.security().next().await.unwrap();
    assert_eq!(security.encryption, Encryption::Ready);
    assert_eq!(app.holds().await, *held);
    let login = app.account.state().login.unwrap();
    let own = login.device.crypto.own_cross_signing().await.unwrap();
    assert!(own.has_private_keys && own.device_signed, "{own:?}");
    assert_eq!(
        devices_of(&app.account.state()).await,
        slice::from_ref(&login.device_id.into_string())
    );
    eventually("the stores of the login before stay", async || phone.places() == (1, 1)).await;
}

/// Looks at how the account of `app` stands for as long as anybody waits, and
/// notes what its user has to hear about it. The app looks now and then, and
/// could do so at any of these moments.
async fn keep_looking(app: &App, concerns: &RefCell<Vec<Concern>>) {
    loop {
        let looks = |modules: Modules| async move { modules.identity.standing().await };
        // Between two logins there is nothing to look at.
        if let Ok(now) = app.online.with(looks).await {
            concerns.borrow_mut().extend(now.concerns);
        }
        SystemClock.sleep(Duration::from_millis(1)).await;
    }
}

/// Nothing but her phone has the keys of Alice. Bob has a key identity. They
/// go on as if nothing had been.
#[test]
fn nobody_notices_that_both_had_to_log_in_again() {
    run(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let person = first.new_person();
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(app_of(&alices, &first, &person), App::of_new_key(&bobs, &second));
        alice.has_set_up().await;
        let chat = alice.start_chat(&bob).await;
        alice.send(&chat, "one").await;
        bob.says(&chat, &["It is me", "one"]).await;
        let community = alice.create_community(JoinMode::Approval).await;
        alice.has_community(&community, Role::Owner).await;
        let room = alice.general(&community).await;
        let written = [
            (alice.writes(&room, text("one")).await, "one"),
            (alice.writes(&room, text("two")).await, "two"),
        ];
        alice.comes_to(&room, &["one", "two"], 0).await;

        let held = (alice.holds().await, bob.holds().await);
        let both_log_in_again = async {
            for app in [&alice, &bob] {
                login_ends(app).await;
            }
            log_in(&first, &logins(&alice.account, &first), &person).await;
            logins(&bob.account, &second).log_in_again_with_key().await.unwrap();
            has_its_keys(&alice, &alices, &held.0).await;
            has_its_keys(&bob, &bobs, &held.1).await;
        };
        // Not even they hear for a moment that somebody had changed anything.
        let concerns = RefCell::new(Vec::new());
        tokio::select! {
            () = both_log_in_again => {}
            () = keep_looking(&alice, &concerns) => {}
            () = keep_looking(&bob, &concerns) => {}
        }
        assert_eq!(*concerns.borrow(), []);

        // The phone has kept these messages. The new device opens them as well.
        alice.has_community(&community, Role::Owner).await;
        alice.comes_to(&room, &["one", "two"], 0).await;
        for (event, body) in &written {
            let event = alice.matrix().event(&room, event).await.unwrap();
            assert_eq!(event.content["body"], *body);
        }
        alice.send(&chat, "two").await;
        bob.says(&chat, &["It is me", "one", "two"]).await;
        bob.send(&chat, "three").await;
        alice.says(&chat, &["It is me", "one", "two", "three"]).await;
        for app in [&alice, &bob] {
            app.shows_chat(&chat, |view| view.alerts.is_empty()).await;
        }
    });
}
