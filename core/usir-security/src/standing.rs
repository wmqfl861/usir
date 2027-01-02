// SPDX-License-Identifier: AGPL-3.0-only

//! How the account's own identity stands: what the user has to hear about it,
//! and whether its QR code may be shown (contracts/formats/identity.md,
//! "发布身份声明").
//!
//! Only decisions, no input or output, as in `contacts.rs`: the provider
//! keeps [`Notes`] in the archive. What a check of the own declaration finds
//! that somebody else signed is noted before this device publishes its own
//! again, which covers it up.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use usir_types::identity::OwnDeclaration;

use crate::b64;
use crate::signing::PublicKey;

/// Something about the account's own identity that the app warns the user
/// about, the most urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Concern {
    /// Somebody else holds the current key of this key identity: they rotated
    /// it, and the server showed that. It stays until the user has replaced
    /// the key.
    KeyLeaked,
    /// The account has another encryption identity than the one that this
    /// device held last. It stays until this device holds the account's, or
    /// the account has that one again.
    IdentityReplaced,
    /// This device has made a new encryption identity for the account by
    /// itself: the key was replaced before, and the server did not give back
    /// what goes with the present one. It stays until the user has read about
    /// it.
    IdentityRebuilt,
    /// Somebody used a key that this key identity has replaced, and the
    /// server showed that. It stays until the user has read about it.
    OldKeyUsed,
    /// Since the key was replaced, the server does not give back some of the
    /// earlier messages any more. It stays until the user has read about it.
    EarlierMessagesLost,
    /// This device has lost the key of its key identity: nobody can read it
    /// any more. While the phone is locked, nobody can tell.
    KeyUnreadable,
    /// A later version of the app stored this device's key identity, or what
    /// leads to the key backups from before the key was replaced.
    UpdateNeeded,
    /// The new key with which the user replaced the one of this key identity
    /// is in place, and everything goes with it: the backups of the old one
    /// open nothing any more. It stays until the user has read about it.
    KeyReplaced,
}

/// How the account's own identity stands, by what this device knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// What the user has to hear about, the most urgent first.
    pub concerns: Vec<Concern>,
    /// Whether the account's user link may be shown as a QR code, which
    /// others verify it in person with. Not while the current key or the
    /// master key in it may be somebody else's as well, nor before a check
    /// has found nothing wrong with them.
    pub shows_qr_code: bool,
}

/// What the checks of the own declaration found, for as long as it matters.
/// The keys are in base64url. A backup of the account takes it along, because
/// the phone it goes to cannot find it out again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Notes {
    /// The current keys that somebody else has rotated, so they hold them.
    leaked: BTreeSet<String>,
    /// The master keys that somebody with a replaced key has declared, so
    /// they hold the private keys.
    shared: BTreeSet<String>,
    /// That somebody used a replaced key.
    old_key: Option<OldKeyUse>,
    /// The keys with which a check last found nothing wrong.
    sound: Option<Keys>,
}

/// A use of a replaced key. It is over once the user was told and the profile
/// shows the own declaration again: what comes after that is another one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct OldKeyUse {
    told: bool,
    covered: bool,
}

impl OldKeyUse {
    fn unless_over(self) -> Option<Self> {
        (!self.told || !self.covered).then_some(self)
    }
}

/// The current key of the key identity and the account's master key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Keys {
    key: String,
    master_key: String,
}

impl Keys {
    fn of(key: &PublicKey, master_key: &PublicKey) -> Self {
        Self {
            key: b64::encode(key),
            master_key: b64::encode(master_key),
        }
    }
}

impl Notes {
    /// After a check of the declaration in the profile gave `found`, when the
    /// current key was `key` and the account's master key `master_key`.
    pub(crate) fn found(mut self, found: OwnDeclaration, key: &PublicKey, master_key: Option<&PublicKey>) -> Self {
        match found {
            OwnDeclaration::Leaked => {
                self.leaked.insert(b64::encode(key));
            }
            OwnDeclaration::Foreign { names_master_key } => {
                if names_master_key {
                    self.shared.extend(master_key.map(|key| b64::encode(key)));
                }
                self.old_key = match self.old_key {
                    Some(known) if !known.covered => Some(known),
                    _ => Some(OldKeyUse::default()),
                };
            }
            OwnDeclaration::Published => {
                self = self.covered();
                self.sound = master_key.map(|master_key| Keys::of(key, master_key));
            }
            OwnDeclaration::Outdated => self.sound = master_key.map(|master_key| Keys::of(key, master_key)),
            OwnDeclaration::NotHeld | OwnDeclaration::NotReset | OwnDeclaration::NoCrossSigning => self.sound = None,
        }
        self
    }

    /// The profile shows the own declaration.
    fn covered(mut self) -> Self {
        let covered = |known| OldKeyUse { covered: true, ..known };
        self.old_key = self.old_key.map(covered).and_then(OldKeyUse::unless_over);
        self
    }

    /// The user has read that somebody used a replaced key.
    pub(crate) fn told(mut self) -> Self {
        let told = |known| OldKeyUse { told: true, ..known };
        self.old_key = self.old_key.map(told).and_then(OldKeyUse::unless_over);
        self
    }

    /// Together with those of the user's own backup. What that found sound may
    /// not be so any more.
    pub(crate) fn join(mut self, theirs: Self) -> Self {
        self.leaked.extend(theirs.leaked);
        self.shared.extend(theirs.shared);
        self.old_key = self.old_key.or(theirs.old_key);
        self
    }

    /// Whether somebody else holds the current key `key`.
    pub(crate) fn is_leaked(&self, key: &PublicKey) -> bool {
        self.leaked.contains(&b64::encode(key))
    }

    /// Whether somebody else holds the private keys of `master_key`.
    pub(crate) fn is_shared(&self, master_key: &PublicKey) -> bool {
        self.shared.contains(&b64::encode(master_key))
    }

    /// Whether the user has to hear that somebody used a replaced key.
    pub(crate) fn has_news_of_an_old_key(&self) -> bool {
        self.old_key.is_some_and(|known| !known.told)
    }

    /// Whether others may take `key` and `master_key` for the account's.
    pub(crate) fn may_be_shown(&self, key: &PublicKey, master_key: &PublicKey) -> bool {
        self.sound == Some(Keys::of(key, master_key)) && !self.is_leaked(key) && !self.is_shared(master_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: PublicKey = [1; 32];
    const MASTER_KEY: PublicKey = [2; 32];
    const FOREIGN: OwnDeclaration = OwnDeclaration::Foreign {
        names_master_key: false,
    };

    fn after(notes: Notes, found: OwnDeclaration) -> Notes {
        notes.found(found, &KEY, Some(&MASTER_KEY))
    }

    /// What was found counts for the very keys it was found with.
    #[test]
    fn a_finding_is_about_its_keys() {
        let fine = after(Notes::default(), OwnDeclaration::Outdated);
        assert!(fine.may_be_shown(&KEY, &MASTER_KEY));
        for (key, master_key) in [(MASTER_KEY, MASTER_KEY), (KEY, KEY)] {
            assert!(!fine.may_be_shown(&key, &master_key));
        }
        let leaked = after(fine.clone(), OwnDeclaration::Leaked);
        assert!(leaked.is_leaked(&KEY) && !leaked.is_leaked(&MASTER_KEY));
        assert!(!leaked.may_be_shown(&KEY, &MASTER_KEY));
        let shared = after(fine, OwnDeclaration::Foreign { names_master_key: true });
        assert!(shared.is_shared(&MASTER_KEY) && !shared.is_shared(&KEY));
        assert!(!shared.may_be_shown(&KEY, &MASTER_KEY));
        // Neither goes away because the profile shows something else.
        for notes in [leaked, shared] {
            assert!(!after(notes, OwnDeclaration::Published).may_be_shown(&KEY, &MASTER_KEY));
        }
    }

    /// Only a check that got as far as the own keys says that they are sound,
    /// and one that got there and did not find them so takes it back.
    #[test]
    fn keys_are_sound_by_the_last_check_that_says_so() {
        let shown = |notes: &Notes| notes.may_be_shown(&KEY, &MASTER_KEY);
        for fine in [OwnDeclaration::Published, OwnDeclaration::Outdated] {
            assert!(!shown(&after(Notes::default(), FOREIGN)));
            let notes = after(after(Notes::default(), fine), FOREIGN);
            assert!(shown(&notes), "{fine:?}");
            for unfit in [
                OwnDeclaration::NotReset,
                OwnDeclaration::NotHeld,
                OwnDeclaration::NoCrossSigning,
            ] {
                assert!(!shown(&after(notes.clone(), unfit)), "{unfit:?}");
            }
        }
    }

    /// A use of a replaced key is over once the user was told and the own
    /// declaration is up again, in whichever order; the next one is said
    /// again.
    #[test]
    fn a_use_of_an_old_key_is_over_when_both_have_happened() {
        let used = after(Notes::default(), FOREIGN);
        assert!(used.has_news_of_an_old_key());
        let told = used.clone().told();
        assert!(!told.has_news_of_an_old_key());
        assert!(!after(told.clone(), FOREIGN).has_news_of_an_old_key(), "the same one");
        let covered = after(used, OwnDeclaration::Published);
        assert!(covered.has_news_of_an_old_key());
        // Another one before the user has read of the first: they read of
        // both, and the later one is still up.
        let again = after(covered.clone(), FOREIGN).told();
        assert!(!after(again, FOREIGN).has_news_of_an_old_key());
        for over in [after(told, OwnDeclaration::Published), covered.told()] {
            assert_eq!(over.old_key, None);
            assert!(after(over, FOREIGN).has_news_of_an_old_key(), "another one");
        }
        assert_eq!(Notes::default().told(), Notes::default());
    }

    /// The names under which an archive and a backup keep the notes. What a
    /// later version adds does not matter here.
    #[test]
    fn notes_are_kept_by_these_names() {
        let notes = after(Notes::default(), OwnDeclaration::Published);
        let notes = after(notes, OwnDeclaration::Leaked);
        let notes = after(notes, OwnDeclaration::Foreign { names_master_key: true });
        let (key, master_key) = (b64::encode(&KEY), b64::encode(&MASTER_KEY));
        let kept = serde_json::json!({
            "leaked": [key],
            "shared": [master_key],
            "old_key": { "told": false, "covered": false },
            "sound": { "key": key, "master_key": master_key },
        });
        assert_eq!(serde_json::to_value(&notes).unwrap(), kept);
        let mut later = kept;
        later["something"] = serde_json::json!(true);
        assert_eq!(serde_json::from_value::<Notes>(later).unwrap(), notes);
        assert_eq!(serde_json::from_str::<Notes>("{}").unwrap(), Notes::default());
    }
}
