// SPDX-License-Identifier: AGPL-3.0-only

//! What this device remembers of the recovery keys and recovery passwords of
//! a regular account (contracts/formats/identity.md, "用过的恢复口令"). One
//! that has opened an earlier identity of the account must not open a later
//! one: the server could put everything of the earlier one back, under a key
//! that the user's own secret opens.
//!
//! That is not the secrets, but by what to know them again: the check values
//! of the keys of Matrix secret storage that they open ([`RecoveryKeyCheck`]).
//! Only decisions, no input or output, as in `standing.rs`.

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use usir_types::MasterKey;
use usir_types::crypto::RecoveryKeyCheck;

/// The secret of Matrix secret storage that takes what a device remembers to
/// the next one, under the key that the recovery key or password opens.
pub(crate) const STORAGE_KEYS_SECRET: &str = "org.usir.storage_keys";

/// The most keys of each kind that a device remembers ([`Known`]). Trying a
/// password on one takes a phone up to a second.
const MOST_USED: usize = 32;
const MOST_SHOWN: usize = 16;
const MOST_TYPED: usize = 8;
/// So many of those that the server showed stay whatever it shows later.
const FIRST_SHOWN: usize = 8;

/// A key of secret storage, by what this device knows it again and with it the
/// secret that opens it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StorageKey {
    #[serde(flatten)]
    pub(crate) check: RecoveryKeyCheck,
    #[serde(flatten)]
    known: Known,
}

/// Where this device knows a key from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
enum Known {
    /// A secret of the user has recovered `identity` with it, or was set to,
    /// on a phone that held that identity.
    Used { identity: MasterKey },
    /// The server had it as the default key of the account, while this device
    /// held `identity`. Only the server says so.
    Shown {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        identity: Option<MasterKey>,
    },
    /// The user typed a secret that did not bring the account's keys back, and
    /// this device made the key up for it. They have it from somewhere: it may
    /// have been the account's once.
    Typed,
}

/// What it means that a secret opens a key, for the identity that the user
/// wants it to recover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meaning {
    /// It has opened another identity: the server may still have that.
    OfAnother,
    /// It has recovered this very one.
    ItsOwn,
    /// It may have opened another one, so it needs to have recovered this one.
    Doubt,
    /// No more than that the server had the key together with this one.
    Nothing,
}

impl StorageKey {
    /// What the server says can only speak against a secret. It could
    /// otherwise talk away what this device knows better.
    pub(crate) fn meaning(&self, identity: &MasterKey) -> Meaning {
        match &self.known {
            Known::Used { identity: used } if used == identity => Meaning::ItsOwn,
            Known::Used { .. } => Meaning::OfAnother,
            Known::Shown { identity: Some(shown) } if shown == identity => Meaning::Nothing,
            Known::Shown { .. } | Known::Typed => Meaning::Doubt,
        }
    }
}

/// Every key that a device remembers, the oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StorageKeys {
    keys: Vec<StorageKey>,
}

/// Why what comes from elsewhere says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// A newer version of the app wrote it: it is not written over.
    Newer,
    Malformed,
}

impl StorageKeys {
    pub(crate) fn iter(&self) -> impl Iterator<Item = &StorageKey> {
        self.keys.iter()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Now that the user's secret recovers `identity`, or is about to. It is
    /// known again by `check`, and by each of `opened` as well.
    pub(crate) fn used(mut self, check: RecoveryKeyCheck, identity: MasterKey, opened: &[StorageKey]) -> Self {
        // One key says all of that. With which other identity it was used stays.
        self.keys.retain(|key| {
            let is_opened = key.check == check || opened.contains(key);
            !is_opened || key.meaning(&identity) == Meaning::OfAnother
        });
        self.add(check, Known::Used { identity })
    }

    /// Now that the server has the key of `check` as the account's default
    /// one, while this device holds `identity`. What is known of it already
    /// stays: the server may show an old one again.
    pub(crate) fn shown(self, check: RecoveryKeyCheck, identity: Option<MasterKey>) -> Self {
        if self.keys.iter().any(|key| key.check == check) {
            return self;
        }
        self.add(check, Known::Shown { identity })
    }

    /// Now that the user has typed a secret, known again by `check`, that did
    /// not bring the account's keys back.
    pub(crate) fn typed(self, check: RecoveryKeyCheck) -> Self {
        if self.keys.iter().any(|key| key.check == check) {
            return self;
        }
        self.add(check, Known::Typed)
    }

    fn add(mut self, check: RecoveryKeyCheck, known: Known) -> Self {
        let is_same_kind = |key: &StorageKey| std::mem::discriminant(&key.known) == std::mem::discriminant(&known);
        let (most, first) = match known {
            Known::Used { .. } => (MOST_USED, 0),
            Known::Shown { .. } => (MOST_SHOWN, FIRST_SHOWN),
            Known::Typed => (MOST_TYPED, 0),
        };
        let of_its_kind = self.keys.iter().enumerate().filter(|(_, key)| is_same_kind(key));
        let of_its_kind: Vec<usize> = of_its_kind.map(|(at, _)| at).collect();
        if of_its_kind.len() >= most {
            self.keys.remove(of_its_kind[first]);
        }
        self.keys.push(StorageKey { check, known });
        self
    }

    /// Together with what another phone of the user remembered, or this one
    /// earlier: `theirs` counts as older.
    pub(crate) fn join(self, theirs: Self) -> Self {
        let all = theirs.keys.into_iter().chain(self.keys);
        all.fold(Self::default(), |known, key| match key.known {
            Known::Used { identity } => known.used(key.check, identity, &[]),
            Known::Shown { identity } => known.shown(key.check, identity),
            Known::Typed => known.typed(key.check),
        })
    }

    /// What goes wherever the account goes, and what stays on this phone: a
    /// secret that the user has only typed may belong to something else.
    pub(crate) fn apart(self) -> [Self; 2] {
        let is_accounts = |key: &StorageKey| key.known != Known::Typed;
        let (accounts, typed) = self.keys.into_iter().partition(is_accounts);
        [accounts, typed].map(|keys| Self { keys })
    }

    /// Reads what goes wherever the account goes, from another phone. `None`
    /// when it is anything else, as one that a user has only typed there.
    pub(crate) fn of_account(json: &Json) -> Option<Self> {
        let known = Self::deserialize(json).ok()?;
        let is_typed = known.iter().any(|key| key.known == Known::Typed);
        (!is_typed).then_some(known)
    }

    /// What goes wherever the account goes, with its version.
    pub(crate) fn to_json(&self) -> Json {
        let [accounts, _] = self.clone().apart();
        json!({ "v": 1, "keys": accounts.keys })
    }

    /// Reads what [`Self::to_json`] gives.
    pub(crate) fn from_json(json: &Json) -> Result<Self, Unread> {
        match json["v"].as_u64() {
            Some(1) => Self::of_account(json).ok_or(Unread::Malformed),
            Some(2..) => Err(Unread::Newer),
            _ => Err(Unread::Malformed),
        }
    }

    /// The text of the secret [`STORAGE_KEYS_SECRET`].
    pub(crate) fn to_secret(&self) -> String {
        self.to_json().to_string()
    }

    /// Reads the text of the secret [`STORAGE_KEYS_SECRET`].
    pub(crate) fn read_secret(text: &str) -> Result<Self, Unread> {
        let secret: Json = serde_json::from_str(text).map_err(|_| Unread::Malformed)?;
        Self::from_json(&secret)
    }
}

#[cfg(test)]
mod tests {
    use usir_types::crypto::KeyDerivation;

    use super::*;

    fn identity(name: &str) -> MasterKey {
        MasterKey::new(name.to_owned())
    }

    /// The key `n`, which a password opens.
    fn check(n: usize) -> RecoveryKeyCheck {
        RecoveryKeyCheck {
            iv: format!("iv {n}"),
            mac: format!("mac {n}"),
            passphrase: Some(KeyDerivation {
                salt: "salt".to_owned(),
                iterations: 500_000,
            }),
        }
    }

    fn numbers(keys: &StorageKeys) -> Vec<usize> {
        let number = |key: &StorageKey| key.check.iv["iv ".len()..].parse().unwrap();
        keys.iter().map(number).collect()
    }

    fn all(keys: &StorageKeys) -> Vec<StorageKey> {
        keys.iter().cloned().collect()
    }

    /// Every way to know a key, for the identity `now` or another one.
    fn every_way(now: &MasterKey) -> [StorageKeys; 6] {
        let none = StorageKeys::default;
        [
            none().used(check(1), now.clone(), &[]),
            none().used(check(2), identity("before"), &[]),
            none().shown(check(3), Some(now.clone())),
            none().shown(check(4), Some(identity("before"))),
            none().shown(check(5), None),
            none().typed(check(6)),
        ]
    }

    /// What the server showed never speaks for a secret, only against it.
    #[test]
    fn each_way_to_know_a_key_means_something_else() {
        let now = identity("now");
        let meanings = every_way(&now).map(|keys| all(&keys)[0].meaning(&now));
        assert_eq!(
            meanings,
            [
                Meaning::ItsOwn,
                Meaning::OfAnother,
                Meaning::Nothing,
                Meaning::Doubt,
                Meaning::Doubt,
                Meaning::Doubt,
            ]
        );
    }

    /// One key is enough to know a secret again, but not to forget with which
    /// identity it was used.
    #[test]
    fn a_secret_is_remembered_once_for_each_identity() {
        let [now, before] = ["now", "before"].map(identity);
        let known = StorageKeys::default()
            .shown(check(1), None)
            .shown(check(2), Some(now.clone()))
            .typed(check(3))
            .used(check(4), before.clone(), &[])
            .used(check(5), now.clone(), &[])
            .shown(check(6), None);
        assert_eq!(numbers(&known), [1, 2, 3, 4, 5, 6]);
        let opened = all(&known)[..5].to_vec();
        let used = known.clone().used(check(7), now.clone(), &opened);
        assert_eq!(numbers(&used), [4, 6, 7]);
        // The same key once more, and with another identity.
        assert_eq!(used.clone().used(check(7), now.clone(), &[]), used);
        let both = used.clone().used(check(4), now.clone(), &[]);
        assert_eq!(numbers(&both), [4, 6, 7, 4]);
        let meanings: Vec<Meaning> = both.iter().map(|key| key.meaning(&now)).collect();
        let (own, other) = (Meaning::ItsOwn, Meaning::OfAnother);
        assert_eq!(meanings, [other, Meaning::Doubt, own, own]);
        // What the server shows changes nothing of what is known.
        for shown in [Some(now), Some(before), None] {
            for n in [4, 6, 7] {
                assert_eq!(used.clone().shown(check(n), shown.clone()), used);
            }
        }
        for n in [4, 6, 7] {
            assert_eq!(used.clone().typed(check(n)), used);
        }
    }

    /// A server that shows one key after the other pushes out neither the
    /// first ones nor what the user used and typed.
    #[test]
    fn only_so_many_are_remembered() {
        let now = identity("now");
        let of_each = StorageKeys::default()
            .used(check(1000), now.clone(), &[])
            .typed(check(1001));
        let shown = (0..100).fold(of_each.clone(), |known, n| known.shown(check(n), None));
        let mut left = vec![1000, 1001];
        left.extend((0..8).chain(92..100));
        assert_eq!(numbers(&shown), left);
        let typed = (200..300).fold(of_each.clone(), |known, n| known.typed(check(n)));
        assert_eq!(numbers(&typed)[..2], [1000, 292]);
        assert_eq!(numbers(&typed)[8..], [299]);
        let used = (300..400).fold(of_each, |known, n| known.used(check(n), now.clone(), &[]));
        assert_eq!(numbers(&used)[..2], [1001, 368]);
        assert_eq!(numbers(&used)[32..], [399]);
        // The same when phones are put together.
        let joined = shown.join(typed).join(used);
        let kinds = [0..100, 200..300, 300..400].map(|kind| {
            let is_of_it = |n: &&usize| kind.contains(*n);
            numbers(&joined).iter().filter(is_of_it).count()
        });
        assert_eq!(kinds, [16, 7, 31]);
        assert_eq!(joined.iter().count(), 16 + 8 + 32);
    }

    /// Two phones together know what either knew, whichever comes first.
    #[test]
    fn two_phones_know_what_either_knew() {
        let [now, before] = ["now", "before"].map(identity);
        let ways = every_way(&now);
        let one = ways.iter().cloned().fold(StorageKeys::default(), StorageKeys::join);
        assert_eq!(one.iter().count(), 6);
        assert_eq!(one.clone().join(StorageKeys::default()), one);
        assert_eq!(StorageKeys::default().join(one.clone()), one);
        assert_eq!(one.clone().join(one.clone()), one);
        // The user's own use counts more than what a server showed or a typed
        // secret.
        let other = StorageKeys::default()
            .used(check(5), now.clone(), &[])
            .used(check(6), before.clone(), &[])
            .used(check(1), before, &[]);
        for joined in [one.clone().join(other.clone()), other.join(one)] {
            let meanings = |n: usize| -> Vec<Meaning> {
                let of_it = joined.iter().filter(|key| key.check == check(n));
                of_it.map(|key| key.meaning(&now)).collect()
            };
            assert_eq!(meanings(5), [Meaning::ItsOwn]);
            assert_eq!([2, 6].map(meanings), [[Meaning::OfAnother], [Meaning::OfAnother]]);
            let both = meanings(1);
            assert!(both.len() == 2 && both.contains(&Meaning::ItsOwn) && both.contains(&Meaning::OfAnother));
        }
    }

    /// The names under which an archive, a backup and the secret keep it. What
    /// a later version adds does not matter here.
    #[test]
    fn keys_are_kept_by_these_names() {
        let mut known = StorageKeys::default()
            .used(check(1), identity("now"), &[])
            .shown(check(2), Some(identity("before")))
            .shown(check(3), None)
            .typed(check(4));
        known.keys[2].check.passphrase = None;
        let passphrase = json!({ "salt": "salt", "iterations": 500_000 });
        let keys = json!([
            { "iv": "iv 1", "mac": "mac 1", "passphrase": passphrase, "from": "used", "identity": "now" },
            { "iv": "iv 2", "mac": "mac 2", "passphrase": passphrase, "from": "shown", "identity": "before" },
            { "iv": "iv 3", "mac": "mac 3", "from": "shown" },
            { "iv": "iv 4", "mac": "mac 4", "passphrase": passphrase, "from": "typed" },
        ]);
        assert_eq!(serde_json::to_value(&known).unwrap(), json!({ "keys": keys }));
        let mut later = json!({ "keys": keys, "something": true });
        later["keys"][0]["something"] = json!(true);
        assert_eq!(serde_json::from_value::<StorageKeys>(later).unwrap(), known);

        // The secret goes without what was only typed.
        let mut accounts = keys;
        let typed = accounts.as_array_mut().unwrap().pop();
        let secret: Json = serde_json::from_str(&known.to_secret()).unwrap();
        assert_eq!(secret, json!({ "v": 1, "keys": accounts }));
        let apart = known.clone().apart().map(|keys| serde_json::to_value(keys).unwrap());
        assert_eq!(apart, [json!({ "keys": accounts }), json!({ "keys": [typed] })]);
        known.keys.pop();
        assert_eq!(StorageKeys::read_secret(&known.to_secret()), Ok(known));
    }

    /// The secrets of `contracts/testvectors/identity/storage-keys.json`, which
    /// the schema of the secret reads the same.
    #[test]
    fn secrets_read_like_the_test_vectors() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/testvectors/identity/storage-keys.json"
        );
        let vectors: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = vectors["secret"].as_array().unwrap();
        assert!(cases.len() > 20);
        for case in cases {
            let read = StorageKeys::read_secret(case["text"].as_str().unwrap());
            let expected = match case["result"].as_str().unwrap() {
                "valid" => Ok(json!({ "v": 1, "keys": case["keys"] })),
                "unsupported_version" => Err(Unread::Newer),
                _ => Err(Unread::Malformed),
            };
            let written = read.map(|keys| serde_json::from_str(&keys.to_secret()).unwrap());
            assert_eq!(written, expected, "{}", case["id"]);
        }
    }
}
