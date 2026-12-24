// SPDX-License-Identifier: AGPL-3.0-only

//! The login passphrase and the second verification, from what the app calls
//! to what the server has then.

use super::*;
use crate::api::auth::{LoginGuard, Reauth};

/// The user gets a code and verifies with it.
async fn verify(world: &World, reauth: &Reauth) {
    world.clock.advance(Duration::from_secs(60));
    let sent = reauth.send_code().await.unwrap();
    assert_eq!((sent.valid_ms, sent.resend_after_ms), (600_000, 60_000));
    let to = server_api::CodeAddress::Email("alice@mail.test".to_owned());
    let code = world.server.last_code(&to).unwrap();
    reauth.verify_code(code, None).await.unwrap();
}

#[tokio::test]
async fn the_app_sets_changes_and_removes_the_login_passphrase() {
    let world = World::new();
    let phone = world.phone().await;
    phone.log_in(&world, "alice@mail.test").await;
    let auth = &phone.auth;
    let none = LoginGuard {
        available: true,
        enabled: false,
        set_at_ms: None,
        wrong_attempts: 0,
        last_wrong_at_ms: None,
    };
    assert_eq!(auth.login_guard().await.unwrap(), none);
    let set = auth.set_login_guard("open sesame".to_owned()).await.unwrap();
    assert!(set.is_none());

    // Somebody else gets the codes and does not know it.
    let stranger = world.phone().await;
    world.clock.advance(Duration::from_secs(60));
    let address = "alice@mail.test".to_owned();
    let to = auth::CodeAddress::Email { address };
    let of_alice = server_api::CodeAddress::from(to.clone());
    let sent = stranger.auth.send_login_code(SERVER.to_owned(), to, None).await;
    sent.unwrap();
    let code = world.server.last_code(&of_alice).unwrap();
    let guess = Some("open barley".to_owned());
    stranger.auth.log_in_with_code(code, guess).await.err().unwrap();
    let set_at = world.clock.now().saturating_sub(Duration::from_secs(60));
    let guessed_at = LoginGuard {
        enabled: true,
        set_at_ms: Some(set_at.as_millis()),
        wrong_attempts: 1,
        last_wrong_at_ms: Some(world.clock.now().as_millis()),
        ..none.clone()
    };
    assert_eq!(auth.login_guard().await.unwrap(), guessed_at);

    let reauth = auth.set_login_guard("open barley".to_owned()).await.unwrap().unwrap();
    let address = "alice@mail.test".to_owned();
    assert!(reauth.identity() == auth::LoginIdentity::Email { address });
    verify(&world, &reauth).await;
    let changed = LoginGuard {
        enabled: true,
        set_at_ms: Some(world.clock.now().as_millis()),
        ..none.clone()
    };
    assert_eq!(auth.login_guard().await.unwrap(), changed);

    let reauth = auth.remove_login_guard().await.unwrap().unwrap();
    verify(&world, &reauth).await;
    assert_eq!(auth.login_guard().await.unwrap(), none);
    assert!(auth.remove_login_guard().await.unwrap().is_none());
}
