// SPDX-License-Identifier: AGPL-3.0-only

//! The user of a key identity looks whether the backup that they have is a
//! good one ([`DeviceIdentity::whose_mnemonic`],
//! [`DeviceIdentity::whose_backup`]).

use super::KeyInBackup::{Current, Earlier, Next, Other};
use super::*;
use crate::backup::body::Front;
use crate::backup::codes as backup_codes;
use crate::stored_key::StoredKey;

/// What somebody has of a key: its words, and a key file.
struct Kept {
    words: String,
    file: Front,
}

impl Kept {
    async fn of(harness: &RealIdentityHarness, identity: &DeviceIdentity) -> Self {
        Self {
            words: harness.mnemonic(identity).await,
            file: identity.key_file_front().await.unwrap(),
        }
    }

    /// Whose key `identity` says that the words are, and that the file has.
    async fn is_whose(&self, identity: &DeviceIdentity) -> Result<KeyInBackup> {
        let words = identity.whose_mnemonic(&self.words).await;
        assert_eq!(identity.whose_backup(&self.file).await, words);
        words
    }
}

#[test]
fn a_backup_is_good_while_it_has_the_present_key() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1600).await;
        let identity = &alice.identity;
        let first = Kept::of(&harness, identity).await;
        let others = Kept::of(&harness, &setup.key_account(1601).await.identity).await;
        assert_eq!(first.is_whose(identity).await, Ok(Current));
        assert_eq!(others.is_whose(identity).await, Ok(Other));

        setup.rotate(&alice).await;
        let second = Kept::of(&harness, identity).await;
        let look = async |state: &str| {
            assert_eq!(first.is_whose(identity).await, Ok(Earlier), "{state}");
            assert_eq!(second.is_whose(identity).await, Ok(Current), "{state}");
            assert_eq!(others.is_whose(identity).await, Ok(Other), "{state}");
        };
        look("everything is there").await;
        harness.set_phone_locked(identity, true);
        look("the phone is locked").await;
        harness.set_phone_locked(identity, false);
        harness.lose_seed(identity);
        look("nobody can read the key").await;
        harness.make_key_identity_unreadable(identity, false).await;
        look("nobody can read whose key it was").await;
    });
}

/// The backup of a new key is a good one as well, from the moment that the key
/// waits: the user keeps both until it is in place.
#[test]
fn a_backup_of_the_next_key_is_good_as_well() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1630).await;
        let identity = &alice.identity;
        let kept = |key: &StoredKey| Kept {
            words: key.words().unwrap().join(" "),
            file: key.key_file(harness.clock.now()),
        };
        let present = Kept::of(&harness, identity).await;
        let dropped = identity.prepare_replacement(MnemonicLanguage::English).await;
        let dropped = kept(&dropped.unwrap());
        assert_eq!(dropped.is_whose(identity).await, Ok(Next));
        identity.discard_next_key().await.unwrap();
        assert_eq!(dropped.is_whose(identity).await, Ok(Other));

        let next = identity.prepare_replacement(MnemonicLanguage::English).await.unwrap();
        let (key, next) = (next.public_key(), kept(&next));
        let look = async |state: &str| {
            assert_eq!(present.is_whose(identity).await, Ok(Current), "{state}");
            assert_eq!(next.is_whose(identity).await, Ok(Next), "{state}");
            assert_eq!(dropped.is_whose(identity).await, Ok(Other), "{state}");
        };
        look("it waits").await;
        harness.set_phone_locked(identity, true);
        look("the phone is locked").await;
        harness.set_phone_locked(identity, false);
        identity.next_key_is_backed_up(&key).await.unwrap();
        look("the user has shown a backup").await;
    });
}

/// A phone that nobody can read any key on, before it ever looked at the
/// account's declaration: it was offline since the account came.
#[test]
fn a_phone_that_knows_no_key_asks_the_server() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1610).await;
        let first = Kept::of(&harness, &alice.identity).await;
        setup.rotate(&alice).await;
        let second = Kept::of(&harness, &alice.identity).await;
        let others = Kept::of(&harness, &setup.key_account(1611).await.identity).await;
        let new = setup.phone(1612);
        new.log_in(&setup.server, &alice.user_id()).await;
        new.identity.restore_from_backup(&second.file).await.unwrap();
        assert_eq!(new.identity.last_signed().await, Ok(None));

        harness.make_key_identity_unreadable(&new.identity, false).await;
        for _ in 0..2 {
            assert_eq!(first.is_whose(&new.identity).await, Ok(Earlier));
            assert_eq!(second.is_whose(&new.identity).await, Ok(Current));
            assert_eq!(others.is_whose(&new.identity).await, Ok(Other));
            // Nor does it know the account ID of its key.
            new.identity.discard_unreadable_key_identity().await.unwrap();
        }

        harness.set_reachable(SERVER, false);
        for kept in [&first, &second] {
            assert_eq!(kept.is_whose(&new.identity).await.unwrap_err().kind, ErrorKind::Network);
        }
        harness.set_reachable(SERVER, true);
        // Nobody can say which key is the present one.
        let reason = "bad_signature".to_owned();
        harness.set_declaration(&alice.user_id(), Some(FakeDeclaration::Invalid { reason }));
        for kept in [&first, &second] {
            let refusal = kept.is_whose(&new.identity).await.unwrap_err();
            assert_eq!(refusal.code, codes::KEY_IDENTITY_UNREADABLE);
        }
        // The key was never replaced, as far as anybody knows.
        harness.set_declaration(&alice.user_id(), None);
        assert_eq!(first.is_whose(&new.identity).await, Ok(Current));
        assert_eq!(others.is_whose(&new.identity).await, Ok(Other));
    });
}

#[test]
fn what_is_no_backup_of_the_account_says_so() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1620).await;
        let identity = &alice.identity;
        let kept = Kept::of(&harness, identity).await;
        let refusal = identity.whose_mnemonic("a boat on the lake").await.unwrap_err();
        assert_eq!(refusal.code, codes::MNEMONIC_WORD_COUNT);
        // The words open an account on every server, the file only its own.
        let elsewhere = StoredKey::from_mnemonic(&kept.words, "hs2.usir.test").unwrap();
        let elsewhere = elsewhere.key_file(harness.clock.now());
        assert_eq!(identity.whose_backup(&elsewhere).await, Ok(Other));

        // A regular account has a key of its own neither here nor in its
        // backup, whatever key waits on the phone.
        let bob = setup.regular_account("bob", 1621).await;
        let made = bob.identity.create_key_identity(SERVER, MnemonicLanguage::English);
        made.await.unwrap();
        let without = bob.identity.backup_front(&bob.user_id()).await.unwrap();
        let refusal = identity.whose_backup(&without).await.unwrap_err();
        assert_eq!(refusal.code, backup_codes::NO_KEY);
        for refusal in [
            kept.is_whose(&bob.identity).await.err(),
            bob.identity.key_file_front().await.err(),
        ] {
            assert_eq!(refusal.unwrap().code, codes::NO_KEY_IDENTITY);
        }

        harness.make_key_identity_unreadable(identity, true).await;
        let refusal = kept.is_whose(identity).await.unwrap_err();
        assert_eq!(refusal.code, codes::KEY_IDENTITY_NEWER);
    });
}
