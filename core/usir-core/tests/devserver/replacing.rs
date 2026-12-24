// SPDX-License-Identifier: AGPL-3.0-only

//! A new key takes the place of the one of a key identity, with the real
//! parts: a chat goes on once the other has confirmed the new identity, and
//! only the new key logs in. What can go wrong in between is tested with fakes
//! (`src/online/tests/replacing.rs`).

use std::path::PathBuf;

use usir_core::account::Phase;
use usir_core::backup_files::BackupFile;
use usir_core::login::Logins;
use usir_security::stored_key::StoredKey;
use usir_testkit::block_on;
use usir_types::IdentityProvider;
use usir_types::error_codes::USIR_AUTH_KEY_SUPERSEDED;
use usir_types::identity::MnemonicLanguage;

use super::account::{Phone, stands};
use super::apps::eventually;
use super::keys::{PASSWORD, back_up, logins, new_key};
use super::online::App;
use super::*;

impl App {
    /// The user has seen what this phone shows of the identity of `user`, and
    /// goes on with it.
    async fn confirms(&self, user: &UserId) {
        let confirmed = self.online.with(|modules| async move {
            let checked = modules.identity.check_contact(user).await?;
            let shown = checked.shown().expect("an identity");
            modules.identity.confirm_contact(user, &shown).await
        });
        confirmed.await.unwrap();
    }
}

/// The user logs in with the key in `file`.
async fn log_in(logins: &Logins, file: PathBuf) -> Result<()> {
    let file = BackupFile::open(file, PASSWORD).await.unwrap();
    let key = StoredKey::from_backup(file.front()).unwrap();
    logins.log_in_with_key(key).await
}

#[test]
fn a_new_key_takes_the_place_of_the_old_one() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let (phone, others, next) = (Phone::new(&server), Phone::new(&server), Phone::new(&server));
        let file = |name: &str| phone.dir.path().join(name);
        let (app, other) = (App::open(&phone).await, App::of_new_account(&others, &server).await);
        new_key(&app.account, &name, file("old.usir")).await;
        logins(&app.account, &server).register_key(None).await.unwrap();
        app.has_set_up().await;
        let (user, before) = (app.user(), app.holds().await);
        let chat = app.start_chat(&other).await;
        app.send(&chat, "one").await;

        let key = app
            .online
            .prepare_key_replacement(MnemonicLanguage::English)
            .await
            .unwrap();
        back_up(app.online.new_key_backup(), &key, file("new.usir")).await;
        app.online.replace_key().await.unwrap().run(&|_| {}).await.unwrap();
        let held = app.holds().await;
        assert_ne!(held, before);

        // What they write now waits until the other has confirmed that.
        app.send(&chat, "two").await;
        let shown = (Some(held.clone()), Some(key.public_key()));
        eventually("others do not see the new key", async || {
            other.sees(&user).await == shown
        })
        .await;
        other.send(&chat, "three").await;
        other.confirms(&user).await;
        for phone in [&other, &app] {
            phone.says(&chat, &["It is me", "one", "two", "three"]).await;
        }

        // A new phone gets what this one holds with the new key alone.
        let new = App::open(&next).await;
        let on_new = logins(&new.account, &server);
        let refused = log_in(&on_new, file("old.usir")).await.unwrap_err();
        assert_eq!(refused.code, USIR_AUTH_KEY_SUPERSEDED);
        log_in(&on_new, file("new.usir")).await.unwrap();
        assert_eq!(stands(&new.account.state()).0, Phase::TakeoverPending);
        assert_eq!(new.user(), user);
        new.account.complete_takeover().await.unwrap();
        new.has_set_up().await;
        assert_eq!(new.holds().await, held);
    });
}
