// SPDX-License-Identifier: AGPL-3.0-only

//! Who wrote a backup.
//!
//! Whoever writes a file chooses its password and what its manifest says, so
//! neither tells that a backup is the user's own. A file by somebody else
//! would bring forged registrations and in-person checks of contacts, and
//! messages waiting to be sent in the user's name. Only the seed or the
//! private master key inside tells, which nobody else can write down.

use usir_types::UserId;

use super::body::Front;
use crate::account_id::{self, AccountKind};
use crate::declaration::MasterSigningKey;
use crate::own_chain::OwnChain;
use crate::signing::PublicKey;

/// Who wrote a backup, which decides what may be imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The user of this account: everything may be imported.
    Own,
    /// Somebody with a key that the identity has rotated away, perhaps the
    /// user before that, perhaps whoever got hold of the old seed. With the
    /// user's consent only room keys, conversations and messages, and of the
    /// conversations not what the modules keep in `data`.
    BeforeRotation,
    /// Nobody can tell: nothing is imported, the backup can only be opened
    /// as a read-only archive.
    Unknown,
}

/// What this phone knows of the account that is logged in on it.
#[derive(Clone, Copy, Debug)]
pub struct LoggedIn<'a> {
    /// The account.
    pub user_id: &'a UserId,
    /// For a key identity: its current key, from the seed that this phone
    /// holds.
    pub current_key: Option<PublicKey>,
    /// For a key identity: its own chain, if this phone has it.
    pub chain: Option<&'a OwnChain>,
    /// For the other accounts: the master key of cross-signing. The one that
    /// this phone has held or accepted before; only if there is none, the
    /// one that the server gives.
    pub master_key: Option<PublicKey>,
}

/// Who wrote the backup that begins with `front`, as seen by a phone that is
/// logged in. Without a login every backup is [`Origin::Unknown`].
pub fn origin(front: &Front, phone: &LoggedIn<'_>) -> Origin {
    if front.user_id != *phone.user_id {
        return Origin::Unknown;
    }
    // By what the account is, not by what the phone has: a key identity whose
    // seed is not here has nothing to compare with. Whoever has an old seed
    // has the old private master key as well.
    if !is_of_key_identity(front) {
        let secret = front.secrets.master.as_deref();
        let master = secret.and_then(|secret| MasterSigningKey::from_secret(secret));
        let own = master.is_some_and(|master| Some(master.public_key()) == phone.master_key);
        return if own { Origin::Own } else { Origin::Unknown };
    }
    let (Some(identity), Some(current_key)) = (&front.identity, phone.current_key) else {
        return Origin::Unknown;
    };
    let key = identity.seed.identity_key().public_key();
    if key == current_key {
        Origin::Own
    } else if phone.chain.is_some_and(|chain| chain.keys().contains(&key)) {
        Origin::BeforeRotation
    } else {
        Origin::Unknown
    }
}

/// Whether the backup that begins with `front` holds what [`origin`] goes by.
/// One without can only ever be read, also by the user who wrote it.
pub fn has_keys(front: &Front) -> bool {
    match is_of_key_identity(front) {
        true => front.identity.is_some(),
        false => front.secrets.master.is_some(),
    }
}

fn is_of_key_identity(front: &Front) -> bool {
    account_id::parse(front.user_id.as_str()).is_ok_and(|id| id.kind == AccountKind::Key)
}

#[cfg(test)]
mod tests {
    use usir_types::time::Timestamp;
    use zeroize::Zeroizing;

    use super::*;
    use crate::backup::body::{BackupIdentity, BackupSecrets};
    use crate::canonical_json::Value;
    use crate::seed::IdentitySeed;
    use crate::{declaration, own_chain};

    const NOW: Timestamp = Timestamp::from_millis(1_797_940_000_000);

    fn seed(number: u8) -> IdentitySeed {
        IdentitySeed::from_bytes([number; 16])
    }

    fn key(number: u8) -> PublicKey {
        seed(number).identity_key().public_key()
    }

    /// The account of an identity that began with seed 1.
    fn user() -> UserId {
        UserId::new(format!("@{}:hs1.usir.test", account_id::key_localpart(&key(1))))
    }

    /// The chain from seed 1 through the others, in turn.
    fn chain(rotated_to: &[u8]) -> OwnChain {
        let mut last = 1;
        let statements = rotated_to.iter().map(|&next| {
            let statement = declaration::rotation_statement(&seed(last).identity_key(), &key(next), NOW);
            last = next;
            statement.unwrap()
        });
        let statements: Vec<_> = statements.collect();
        if statements.is_empty() {
            return OwnChain::unrotated(key(1));
        }
        own_chain::verify_own_chain(&Value::Array(statements), user().as_str(), &key(last)).unwrap()
    }

    /// The backup of a phone with this seed and chain.
    fn backup(number: u8, chain: OwnChain) -> Front {
        Front {
            user_id: user(),
            created: NOW,
            identity: Some(BackupIdentity {
                seed: seed(number),
                chain,
                declaration: None,
            }),
            secrets: BackupSecrets::default(),
        }
    }

    #[test]
    fn a_key_identity_knows_its_own_backups_by_the_seed() {
        let (user_id, rotated) = (user(), chain(&[2, 3]));
        let phone = LoggedIn {
            user_id: &user_id,
            current_key: Some(key(3)),
            chain: Some(&rotated),
            master_key: None,
        };
        assert_eq!(origin(&backup(3, chain(&[2, 3])), &phone), Origin::Own);
        assert!(has_keys(&backup(3, chain(&[2, 3]))));
        assert_eq!(origin(&backup(2, chain(&[2])), &phone), Origin::BeforeRotation);
        assert_eq!(origin(&backup(1, chain(&[])), &phone), Origin::BeforeRotation);
        // Another chain from the same root: whoever holds an old key makes one.
        assert_eq!(origin(&backup(4, chain(&[4])), &phone), Origin::Unknown);
        // Without a seed, even if everything else is right.
        let mut without = backup(3, chain(&[2, 3]));
        without.identity = None;
        without.secrets.master = Some(Zeroizing::new(crate::b64::encode(&[7; 32])));
        assert_eq!(origin(&without, &phone), Origin::Unknown);
        assert!(!has_keys(&without));
        // A phone that could not read its own chain knows its current seed.
        let phone = LoggedIn { chain: None, ..phone };
        assert_eq!(origin(&backup(3, chain(&[2, 3])), &phone), Origin::Own);
        assert_eq!(origin(&backup(2, chain(&[2])), &phone), Origin::Unknown);
    }

    /// The master key says nothing for a key identity: one that rotated its
    /// key and then reset cross-signing later still has the old one, which
    /// whoever holds the old seed has as well.
    #[test]
    fn a_key_identity_without_its_seed_here_knows_no_backup() {
        let user_id = user();
        let master = MasterSigningKey::from_bytes(&[7; 32]);
        let phone = LoggedIn {
            user_id: &user_id,
            current_key: None,
            chain: None,
            master_key: Some(master.public_key()),
        };
        let mut backup = backup(1, chain(&[]));
        backup.secrets.master = Some(Zeroizing::new(crate::b64::encode(&[7; 32])));
        assert_eq!(origin(&backup, &phone), Origin::Unknown);
    }

    #[test]
    fn another_account_is_never_ones_own() {
        // The same identity on another server.
        let user_id = UserId::new(user().as_str().replace("hs1", "hs2"));
        let phone = LoggedIn {
            user_id: &user_id,
            current_key: Some(key(1)),
            chain: None,
            master_key: None,
        };
        assert_eq!(origin(&backup(1, chain(&[])), &phone), Origin::Unknown);
    }

    #[test]
    fn a_regular_account_knows_its_own_backups_by_the_master_key() {
        let user_id = UserId::new("@uaaaaaaaaaaaaaaaa:hs1.usir.test");
        let private = |number: u8| Zeroizing::new(crate::b64::encode(&[number; 32]));
        let public = |number: u8| MasterSigningKey::from_bytes(&[number; 32]).public_key();
        let backup = |master: Option<Zeroizing<String>>| Front {
            user_id: user_id.clone(),
            created: NOW,
            identity: None,
            secrets: BackupSecrets {
                master,
                self_signing: Some(private(9)),
                ..BackupSecrets::default()
            },
        };
        let phone = LoggedIn {
            user_id: &user_id,
            current_key: None,
            chain: None,
            master_key: Some(public(5)),
        };
        // The private keys are written in standard base64; these have the
        // same digits in both alphabets.
        assert_eq!(origin(&backup(Some(private(5))), &phone), Origin::Own);
        assert!(has_keys(&backup(Some(private(5)))));
        assert_eq!(origin(&backup(Some(private(6))), &phone), Origin::Unknown);
        assert_eq!(
            origin(&backup(Some(Zeroizing::new("no key".to_owned()))), &phone),
            Origin::Unknown
        );
        assert_eq!(origin(&backup(None), &phone), Origin::Unknown);
        assert!(!has_keys(&backup(None)));
        // An account without cross-signing has nothing to compare with.
        let phone = LoggedIn {
            master_key: None,
            ..phone
        };
        assert_eq!(origin(&backup(None), &phone), Origin::Unknown);
        assert_eq!(origin(&backup(Some(private(5))), &phone), Origin::Unknown);
    }
}
