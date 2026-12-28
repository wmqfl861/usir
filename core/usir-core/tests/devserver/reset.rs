// SPDX-License-Identifier: AGPL-3.0-only

//! Starting over with a new encryption identity, with the real parts: the
//! server takes it only from the user, and what they gave for it brings it to
//! a new phone. What can go wrong in between is tested with fakes
//! (`src/online/tests/reset.rs`).

use usir_core::account::Phase;
use usir_core::login::Logins;
use usir_testkit::block_on;
use usir_types::crypto::{RecoveryPassphrase, RecoverySecret};
use usir_types::identity::{DeclarationStatus, codes as identity_codes};
use usir_types::matrix::codes;
use usir_types::{IdentityProvider, MasterKey};

use super::account::{Phone, stands};
use super::apps::eventually;
use super::keys::{logins, new_key};
use super::online::App;
use super::*;

/// What recovers the account before, one after the other, and after.
const FIRST: &str = "a kite above the harbour";
const OLD: &str = "a boat on the lake";
const NEW: &str = "seven boats at midnight";

impl App {
    /// The identity that this phone holds.
    pub(super) async fn holds(&self) -> MasterKey {
        let login = self.account.state().login.unwrap();
        login.device.crypto.held_master_key().await.unwrap().unwrap()
    }

    /// The identity that `secret` brings to this phone.
    async fn recovers(&self, secret: &str) -> Result<MasterKey> {
        let secret = RecoverySecret::Passphrase(RecoveryPassphrase::new(secret.to_owned())?);
        let login = self.account.state().login.unwrap();
        login.device.crypto.recover(&secret).await?;
        Ok(self.holds().await)
    }

    /// Nobody starts over here with any of the `secrets`.
    async fn takes_none_of(&self, logins: &Logins, secrets: &[&str]) {
        for secret in secrets {
            let refused = self.online.reset_identity(logins, Some(secret)).await;
            assert_eq!(refused.err().unwrap().code, identity_codes::RECOVERY_SECRET_REUSED);
        }
    }

    /// The identity that this phone sees of `user`, and the key that they
    /// declare it with.
    pub(super) async fn sees(&self, user: &UserId) -> (Option<MasterKey>, Option<IdentityPublicKey>) {
        let checked = self
            .online
            .with(|modules| async move { modules.identity.check_contact(user).await });
        let checked = checked.await.unwrap();
        let key = checked.key_identity.and_then(|key| match key.declaration {
            DeclarationStatus::Valid { presented, .. } => Some(presented.key),
            _ => None,
        });
        (checked.master_key, key)
    }
}

/// `person`, who has an account at Google, logs in with it.
pub(super) async fn log_in(server: &SynapseHarness, logins: &Logins, person: &str) {
    let service = LoginService::Google;
    let prompt = logins.start_service_login(&server.address.name, service).await;
    let token = server.dev.id_token(service, person, &prompt.unwrap().nonce).await;
    logins.log_in_with_service(Some(&token.unwrap()), None).await.unwrap();
}

#[test]
fn a_regular_account_starts_over_once_the_user_is_verified() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let person = server.new_person();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let app = App::open(&old_phone).await;
        let on_app = logins(&app.account, &server);
        log_in(&server, &on_app, &person).await;
        app.has_set_up().await;
        app.online.set_recovery(FIRST).await.unwrap();
        app.online.set_recovery(OLD).await.unwrap();
        let before = app.holds().await;
        app.takes_none_of(&on_app, &[FIRST, OLD]).await;

        let reauth = app.online.reset_identity(&on_app, Some(NEW)).await.unwrap();
        let reauth = reauth.expect("a second verification");
        let nonce = reauth.start_service().await.unwrap().nonce;
        let token = server.dev.id_token(LoginService::Google, &person, &nonce).await;
        assert_eq!(app.holds().await, before);
        reauth.verify_with_service(Some(&token.unwrap())).await.unwrap();
        let after = app.holds().await;
        assert_ne!(after, before);

        // On a new phone what recovered the account before opens nothing any
        // more. What the user gave now brings the new identity.
        let new = App::open(&new_phone).await;
        let on_new = logins(&new.account, &server);
        log_in(&server, &on_new, &person).await;
        assert_eq!(stands(&new.account.state()).0, Phase::TakeoverPending);
        let refused = new.recovers(OLD).await.unwrap_err();
        assert_eq!(refused.code, codes::RECOVERY_SECRET_WRONG);
        assert_eq!(new.recovers(NEW).await.unwrap(), after);

        // It also brings by what a phone knows all the others again.
        new.online.restore_from_server(Some(NEW)).await.unwrap().await.unwrap();
        new.takes_none_of(&on_new, &[FIRST, OLD, NEW]).await;
    });
}

#[test]
fn a_key_identity_starts_over_and_others_see_it() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let (phone, others) = (Phone::new(&server), Phone::new(&server));
        let app = App::open(&phone).await;
        let on_app = logins(&app.account, &server);
        let (user, _) = new_key(&app.account, &name, phone.dir.path().join("key.usir")).await;
        on_app.register_key(None).await.unwrap();
        app.has_set_up().await;
        let before = app.holds().await;

        let reauth = app.online.reset_identity(&on_app, None).await.unwrap();
        assert!(reauth.is_none(), "the key signs for it");
        let after = app.holds().await;
        assert_ne!(after, before);

        // The declaration that goes with it follows.
        let other = App::of_new_account(&others, &server).await;
        let vouches = async || {
            let (identity, key) = other.sees(&user).await;
            identity.as_ref() == Some(&after) && key.is_some()
        };
        eventually("others do not see the new identity", vouches).await;
    });
}
