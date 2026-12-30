// SPDX-License-Identifier: AGPL-3.0-only

//! What the user had begun on the old phone broke off, and they go on with
//! another one, which that phone verifies. The new one finds in the account
//! that it did not come to its end. Where it can break off is tested on
//! stand-ins (`src/provider/tests/{changing_phones,resetting}.rs`). Here are
//! the secret storage, the key backup and what the two clients keep of them as
//! they really are.

use usir_security::provider::{Recovery, ResetStarted};
use usir_types::MasterKey;
use usir_types::crypto::{ReauthCredential, RecoveryState};
use usir_types::identity::codes as identity_codes;
use usir_types::matrix::codes;

use super::chat::Chat;
use super::from_server::{Left, protected, verify, verify_until};
use super::setting_up::Road;
use super::*;

const PASSWORD: &str = "seven boats at midnight";

/// The password brings back the encryption identity, but not who is at the
/// other end of the direct chats. The new phone does not say that it is set.
#[test]
fn a_password_that_was_set_by_half_is_set_again() {
    usir_testkit::block_on(async {
        let world = World::new();
        let road = Road::to(&world.first, false);
        let old = world.phone_by(&road.url, &world.first).await;
        old.log_in_to(&world.first.login().await.expect("development login"))
            .await;
        protected(&old).await;
        let mut chat = Chat::begin(&world, &old).await;
        let left = Left::of(&old, &chat).await;
        road.breaks_at("PUT /_matrix/client/v3/user/*/account_data/org.usir.record_key");
        old.identity.set_recovery(PASSWORD).await.expect_err("the road broke");
        road.mend();

        let new = world.device_of(&world.first, &left.user).await;
        left.first_sync(&new, &chat).await;
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::NotHeld);
        verify(&new, &old).await;
        drop(old);
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::Ready);
        assert_eq!(new.recovery().await, Recovery::Missing);
        new.identity.set_recovery(PASSWORD).await.expect("set it again");
        assert_eq!(new.recovery().await, Recovery::Password);
        new.brings_everything_to_a_third_one(&world, &mut chat).await;
    });
}

/// The server has taken the new identity, and still has the secret storage and
/// the key backup of the old one. The new phone does the rest by itself.
#[test]
fn the_next_phone_finishes_a_reset() {
    usir_testkit::block_on(async {
        let world = World::new();
        let road = Road::to(&world.first, false);
        let old = world.phone_by(&road.url, &world.first).await;
        let (person, login) = world.first.google_login().await.expect("an account at Google");
        old.log_in_to(&login).await;
        let recovery_key = protected(&old).await;
        let mut chat = Chat::begin(&world, &old).await;
        let left = Left::of(&old, &chat).await;
        let backup = old.key_backup().await;

        let started = old.identity.start_reset(Some(PASSWORD)).await.expect("start over");
        let ResetStarted::NeedsReauth(pending) = started else {
            panic!("the server asked for no second verification");
        };
        let credential = world.first.google_reauth(&person, &pending.uia_session).await;
        let credential = ReauthCredential::new(credential.expect("a second verification"));
        road.breaks_at("PUT /_matrix/client/v3/user/*/account_data/m.secret_storage.key.*");
        let finished = old.identity.finish_reset(&pending, &credential).await;
        finished.expect_err("the road broke");
        road.mend();
        assert!(old.identity.is_half_reset().await.expect("the archive"));
        let identity = old.own().await.master_key.expect("a master key");
        assert_ne!(identity, left.master_key);

        let new = world.device_of(&world.first, &left.user).await;
        left.first_sync(&new, &chat).await;
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::NotHeld);
        // The old phone has no record key for the new identity.
        let has_the_rest = async || {
            let state = new.matrix.recovery_state().await.expect("the secret storage");
            new.own().await.has_private_keys && state == RecoveryState::Enabled
        };
        verify_until(&new, &old, has_the_rest).await;
        drop(old);
        assert_eq!(new.key_backup().await["version"], backup["version"]);
        assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::Ready);
        assert_ne!(new.key_backup().await["version"], backup["version"]);
        assert_eq!(new.recovery().await, Recovery::Missing);
        for (event, body) in &chat.said {
            new.reads(&chat.room, event, body).await;
        }
        let refused = new.identity.set_recovery(&recovery_key).await;
        let refused = refused.expect_err("what opened the earlier identity");
        assert_eq!(refused.code, identity_codes::RECOVERY_SECRET_REUSED);
        new.identity.set_recovery(PASSWORD).await.expect("a password");
        assert_eq!(new.recovery().await, Recovery::Password);

        let third = world.device_of(&world.first, &left.user).await;
        let refused = third.identity.restore_keys(Some(&recovery_key)).await;
        let refused = refused.expect_err("what opened the earlier identity");
        assert_eq!(refused.code, codes::RECOVERY_SECRET_WRONG);
        chat.knows_that(&left.user, &identity).await;
        new.brings_everything_to_a_third_one(&world, &mut chat).await;
    });
}

impl Chat {
    /// Bob has made sure that the account has the new `identity`.
    async fn knows_that(&self, user: &UserId, identity: &MasterKey) {
        self.bob.is_with(&self.room, user, identity).await;
    }
}

impl Phone {
    /// What this phone tells the user about what recovers the account.
    async fn recovery(&self) -> Recovery {
        self.identity.look_at_recovery().await.expect("look at it");
        let known = self.identity.known_recovery().await.expect("the archive");
        known.expect("it has looked").has
    }

    /// Whoever types [`PASSWORD`] on a third phone gets everything that this
    /// one has.
    async fn brings_everything_to_a_third_one(self, world: &World, chat: &mut Chat) {
        let left = Left::by(self, chat).await;
        let third = world.device_of(&world.first, &left.user).await;
        left.comes_back_with(PASSWORD, &third, chat).await;
    }
}
