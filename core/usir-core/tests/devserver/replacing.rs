// SPDX-License-Identifier: AGPL-3.0-only

//! A new key takes the place of the one of a key identity, with the real
//! parts: the other side of a chat hears of it, the chat goes on once they
//! have confirmed the new identity, and only the new key logs in. What can go
//! wrong in between is tested with fakes (`src/online/tests/replacing.rs`).

use std::future::ready;
use std::path::PathBuf;

use futures::StreamExt;
use usir_core::account::Phase;
use usir_core::backup_files::BackupFile;
use usir_security::stored_key::StoredKey;
use usir_types::clock::timeout;
use usir_types::error_codes::USIR_AUTH_KEY_SUPERSEDED;
use usir_types::identity::{MnemonicLanguage, ROTATION_NOTICE};
use usir_types::matrix::SyncItem;

use super::account::{Phone, stands};
use super::apps::{STEP, eventually, run};
use super::keys::{PASSWORD, back_up, logins, new_key};
use super::online::App;
use super::*;

/// The key in `file`.
async fn key_in(file: PathBuf) -> StoredKey {
    let file = BackupFile::open(file, PASSWORD).await.unwrap();
    StoredKey::from_backup(file.front()).unwrap()
}

#[test]
fn a_new_key_takes_the_place_of_the_old_one() {
    run(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let (phone, others) = (Phone::new(&server), Phone::new(&server));
        let file = |name: &str| phone.dir.path().join(name);
        let (app, other) = (App::open(&phone).await, App::of_new_account(&others, &server).await);
        new_key(&app.account, &name, file("old.usir")).await;
        logins(&app.account, &server).register_key(None).await.unwrap();
        app.has_set_up().await;
        let (user, before) = (app.user(), app.holds().await);
        let chat = app.start_chat(&other).await;
        app.send(&chat, "one").await;
        let mut notices = other.matrix().subscribe().filter_map(|item| {
            ready(match item {
                SyncItem::ToDevice(event) if event.event_type == ROTATION_NOTICE => Some(event.sender),
                _ => None,
            })
        });

        let key = app
            .online
            .prepare_key_replacement(MnemonicLanguage::English)
            .await
            .unwrap();
        back_up(app.online.new_key_backup(), &key, file("new.usir")).await;
        app.online.replace_key().await.unwrap().run(&|_| {}).await.unwrap();
        let held = app.holds().await;
        assert_ne!(held, before);
        let told = timeout(&SystemClock, STEP, notices.next()).await;
        assert_eq!(told.expect("nobody tells the other of it"), Some(user.clone()));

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

        // A new phone gets what this one holds with the new key alone, be it in
        // a file or as words.
        let words = StoredKey::from_mnemonic(&key.words().unwrap().join(" "), &name).unwrap();
        let next = [Phone::new(&server), Phone::new(&server)];
        for (phone, key) in next.iter().zip([key_in(file("new.usir")).await, words]) {
            let new = App::open(phone).await;
            let logins = logins(&new.account, &server);
            let refused = logins.log_in_with_key(key_in(file("old.usir")).await).await;
            assert_eq!(refused.unwrap_err().code, USIR_AUTH_KEY_SUPERSEDED);
            logins.log_in_with_key(key).await.unwrap();
            assert_eq!(stands(&new.account.state()).0, Phase::TakeoverPending);
            assert_eq!(new.user(), user);
            new.account.complete_takeover().await.unwrap();
            new.has_set_up().await;
            assert_eq!(new.holds().await, held);
        }
    });
}
