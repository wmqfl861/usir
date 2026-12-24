// SPDX-License-Identifier: AGPL-3.0-only

//! The login passphrase, deleting the account and the second verification,
//! from what the app calls to what the server has then.

use super::*;
use crate::api::auth::{LoginGuard, Reauth};

impl Phone {
    /// What the app hears of the account's security.
    fn security(&self) -> SecurityState {
        security_state(&self.core.account.state())
    }
}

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

#[tokio::test]
async fn the_app_deletes_an_account_after_the_second_verification() {
    let world = World::new();
    let phone = world.phone().await;
    let (_, user) = phone.log_in(&world, "alice@mail.test").await;
    phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
    let reauth = phone.auth.delete_account(true).await.unwrap().unwrap();
    verify(&world, &reauth).await;
    let deleted = Some(SessionReason::AccountDeleted);
    phone
        .hears(state(SessionPhase::ReadOnly, user.as_deref(), deleted))
        .await;

    // The server has nobody any more who logs in with that address.
    let (outcome, somebody_new) = world.phone().await.log_in(&world, "alice@mail.test").await;
    assert_eq!(outcome, auth::LoginOutcome::NewAccount);
    assert_ne!(somebody_new, user);
}

#[tokio::test]
async fn the_app_knows_a_key_identity_before_it_deletes_one() {
    let world = World::new();
    let phone = world.phone().await;
    let nobody = SecurityState {
        key_identity: false,
        encryption: EncryptionState::Unknown,
        recovery: RecoveryState::Unknown,
        key_replacement: KeyReplacement::None,
        alerts: Vec::new(),
    };
    assert_eq!(phone.security(), nobody);
    phone.sign_up().await;
    let key_identity = SecurityState {
        key_identity: true,
        recovery: RecoveryState::IdentityBackup,
        ..nobody.clone()
    };
    assert_eq!(phone.security(), key_identity);
    // It stays one when the user has only its messages left.
    phone.auth.log_out(true).await.unwrap();
    assert_eq!(phone.security(), key_identity);

    // Nothing stands between the user and the end of the account.
    let phone = world.phone().await;
    phone.sign_up().await;
    assert!(phone.auth.delete_account(false).await.unwrap().is_none());
    phone.hears(state(SessionPhase::SignedOut, None, None)).await;
    assert_eq!(phone.security(), nobody);

    phone.log_in(&world, "alice@mail.test").await;
    assert_eq!(phone.security(), nobody);
}
