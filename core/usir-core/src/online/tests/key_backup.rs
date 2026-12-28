// SPDX-License-Identifier: AGPL-3.0-only

//! The user of a key identity looks after the backup of their key.

use std::fs;

use usir_security::backup::codes as backup_codes;
use usir_security::mnemonic::{self, Language};
use usir_security::provider::KeyInBackup;
use usir_security::seed::IdentitySeed;
use usir_types::Result;
use usir_types::error::codes as error_codes;
use usir_types::identity::{MnemonicLanguage, codes};
use usir_types::secret_store::codes as store_codes;

use super::*;
use crate::backup_files::tests::{PASSWORD, write};
use crate::test_phone::{KEY, SEED_NAME, from_words, keys_phone};

fn words(seed: [u8; 16]) -> String {
    mnemonic::to_text(&IdentitySeed::from_bytes(seed), Language::ChineseSimplified).to_string()
}

fn code<T>(result: Result<T>) -> String {
    result.err().expect("an error").code
}

#[tokio::test]
async fn the_user_saves_the_key_and_checks_what_they_have() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let app = App::open(&world, phone).await;
    let (online, secrets) = (&app.online, &app.phone.edge.secrets);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("key.usir");
    assert_eq!(
        code(online.save_key_file(path.clone(), "too short").await),
        backup_codes::PASSWORD_WEAK
    );
    online.save_key_file(path.clone(), PASSWORD).await.unwrap();
    assert_eq!(
        code(online.check_key_file(path.clone(), "a boat on the sea").await),
        backup_codes::WRONG_PASSWORD
    );
    let look = async |saves: Option<&str>| {
        let found = online.check_key_file(path.clone(), PASSWORD).await;
        assert_eq!(found, Ok(KeyInBackup::Current));
        assert_eq!(online.check_mnemonic(&words(KEY)).await, Ok(KeyInBackup::Current));
        assert_eq!(online.check_mnemonic(&words([8; 16])).await, Ok(KeyInBackup::Other));
        let saved = online.save_key_file(dir.path().join("another.usir"), PASSWORD).await;
        assert_eq!(saved.err().map(|refusal| refusal.code).as_deref(), saves);
    };
    secrets.set_locked(true);
    look(Some(store_codes::LOCKED)).await;
    secrets.set_locked(false);
    secrets.lose(SEED_NAME);
    look(Some(codes::KEY_IDENTITY_UNREADABLE)).await;

    app.account.log_out(true).await.unwrap();
    assert_eq!(code(online.check_mnemonic(&words(KEY)).await), error_codes::NO_SESSION);
}

/// A file is a good backup only when it is whole, which its beginning does
/// not tell.
#[tokio::test]
async fn a_file_with_the_key_is_read_to_its_end() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let app = App::open(&world, phone).await;
    let dir = tempfile::tempdir().unwrap();
    let next = app.online.prepare_key_replacement(MnemonicLanguage::English).await;
    for (key, whole, cut) in [
        (from_words(KEY), KeyInBackup::Current, Err(backup_codes::DAMAGED)),
        (next.unwrap(), KeyInBackup::Next, Err(backup_codes::DAMAGED)),
        (from_words([8; 16]), KeyInBackup::Other, Ok(KeyInBackup::Other)),
    ] {
        let path = write(&dir, &key.key_file(world.clock.now()), 300);
        let check = async || app.online.check_key_file(path.clone(), PASSWORD).await;
        assert_eq!(check().await, Ok(whole));
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 1000]).unwrap();
        let found = check().await;
        assert_eq!(
            found.as_ref().map_err(|refusal| &*refusal.code),
            cut.as_ref().map_err(|code| *code)
        );
    }
}

#[tokio::test]
async fn a_regular_account_has_no_key() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, &from_words(KEY).key_file(world.clock.now()), 0);
    for refusal in [
        code(app.online.check_mnemonic(&words(KEY)).await),
        code(app.online.check_key_file(path, PASSWORD).await),
        code(app.online.save_key_file(dir.path().join("key.usir"), PASSWORD).await),
    ] {
        assert_eq!(refusal, codes::NO_KEY_IDENTITY);
    }
}
