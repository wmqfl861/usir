// SPDX-License-Identifier: AGPL-3.0-only

//! How what is remembered is written, and what a backup adds to it. How a
//! check reads against it is in the conformance suite.

use usir_testkit::platform::SeededRng;
use usir_types::Rng as _;

use super::*;

const CREATED: i64 = 100;

fn key(n: u8) -> IdentityPublicKey {
    IdentityPublicKey::new(b64::encode(&[n; 32]))
}

/// The chain of the keys `numbers`.
fn chain(numbers: &[u8]) -> Vec<IdentityPublicKey> {
    numbers.iter().map(|n| key(*n)).collect()
}

fn root() -> String {
    account_id::root_id(&[1; 32])
}

/// The account on `server` of the key identity with the root key `key(1)`.
fn account_on(server: &str) -> UserId {
    UserId::new(format!("@k{}:{server}.usir.test", root()))
}

fn home() -> UserId {
    account_on("hs1")
}

fn regular() -> UserId {
    UserId::new("@u3kkjgvdwq2mf6hxz8pt5rwabcd:hs1.usir.test")
}

fn master(name: &str) -> MasterKey {
    MasterKey::new(name)
}

fn shows(declaration: Declared, master_key: &str) -> Fetched {
    Fetched {
        master_key: Some(master(master_key)),
        verified_by: None,
        declaration,
        others_rechecked: true,
    }
}

/// What the server shows while the declaration is one of `numbers`, made at
/// `ts`.
fn declares(numbers: &[u8], master_key: &str, ts: i64) -> Fetched {
    let chain = chain(numbers);
    shows(Declared::Valid { chain, ts }, master_key)
}

/// A declaration that is not to be relied on.
fn fails(reason: &str) -> Declared {
    Declared::Invalid {
        reason: reason.to_owned(),
    }
}

/// What an account that is no key identity shows.
fn uses(master_key: &str) -> Fetched {
    shows(Declared::Missing, master_key)
}

impl Memory {
    /// Changes what is remembered as the provider does.
    fn change<T>(&mut self, user: &UserId, change: impl FnOnce(&mut Contact) -> T) -> T {
        fn put<T>(of: &mut BTreeMap<UserId, T>, user: &UserId, value: Option<T>) {
            match value {
                Some(value) => of.insert(user.clone(), value),
                None => of.remove(user),
            };
        }
        let mut contact = self.contact(user.clone(), None);
        let answer = change(&mut contact);
        (self.root, self.scan) = (contact.root, contact.scan);
        put(&mut self.in_person, user, contact.in_person);
        put(&mut self.accepted, user, contact.accepted);
        put(&mut self.last, user, contact.last);
        answer
    }

    fn check(&mut self, user: &UserId, fetched: &Fetched) -> IdentityCheck {
        self.check_at(user, fetched, 0)
    }

    /// Checks at that time, in milliseconds.
    fn check_at(&mut self, user: &UserId, fetched: &Fetched, now: i64) -> IdentityCheck {
        let now = Timestamp::from_millis(now);
        self.change(user, |contact| contact.check(fetched.clone(), now).0)
    }

    /// Checks and confirms what that found.
    fn confirm(&mut self, user: &UserId, fetched: &Fetched) -> Result<IdentityCheck> {
        let shown = self.check(user, fetched).shown().expect("a master key");
        self.change(user, |contact| Ok(contact.confirm(&shown)?.0))
    }

    /// Checks, and scans the phone of the contact, which has the keys that
    /// `fetched` shows, or `current` when that shows none.
    fn scan(&mut self, user: &UserId, fetched: &Fetched, current: u8) -> Result<IdentityCheck> {
        self.check(user, fetched);
        let current_key = match &fetched.declaration {
            _ if root_id(user).is_none() => None,
            Declared::Valid { chain, .. } => chain.last().cloned(),
            _ => Some(key(current)),
        };
        let scanned = ScannedIdentity {
            master_key: fetched.master_key.clone().expect("a master key"),
            current_key,
        };
        self.change(user, |contact| Ok(contact.verify_in_person(&scanned)?.0))
    }

    /// Reads the peer record that was written at `updated_ts` when `numbers`
    /// and `master_key` were accepted.
    fn record(&mut self, user: &UserId, numbers: &[u8], master_key: &str, updated_ts: i64) {
        let record = RecordedIdentity {
            master_key: master(master_key),
            chain_end: chain_end(&chain(numbers)),
            declaration_ts: 1,
            updated_ts,
        };
        self.change(user, |contact| contact.remember_record(&record).map(drop).unwrap());
    }

    /// The notice of `user` comes that its chain is that of `numbers` now, as
    /// the provider takes it: `None` when it does not look into it.
    fn hear_at(&mut self, user: &UserId, numbers: &[u8], now: i64) -> Option<Vec<IdentityEvent>> {
        let now = Timestamp::from_millis(now);
        self.change(user, |contact| {
            contact.is_remembered().then(|| contact.hear(&chain(numbers), now))
        })
    }

    /// What `fetched` reads as, changing nothing.
    fn reads(&self, user: &UserId, fetched: &Fetched) -> IdentityCheck {
        self.contact(user.clone(), None).reread(fetched)
    }

    /// What a backup that this device writes at `created_ts` has for the
    /// device that takes it: the last checks are not in it.
    fn backup(&self, created_ts: i64) -> Self {
        fn again<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
            serde_json::from_slice(&serde_json::to_vec(value).unwrap()).unwrap()
        }
        let accepted = |(user, accepted): (&UserId, &Accepted)| (user.clone(), again(accepted).taken_over(created_ts));
        Self {
            root: self
                .root
                .as_ref()
                .map(|root_memory| again(root_memory).taken_over(&root(), created_ts).expect("sound")),
            scan: self
                .scan
                .as_ref()
                .map(|scan| again(scan).taken_over(&root()).expect("sound")),
            accepted: self.accepted.iter().map(accepted).collect(),
            in_person: self.in_person.clone(),
            last: BTreeMap::new(),
        }
    }

    /// This memory with what `backup` adds.
    fn with(&self, backup: &Self) -> (Self, Vec<IdentityEvent>) {
        self.join(backup.clone(), None)
    }
}

/// A device that has seen or been told nothing but what `change` does.
fn device(change: impl FnOnce(&mut Memory)) -> Memory {
    let mut memory = Memory::default();
    change(&mut memory);
    memory
}

fn declaration_of(check: &IdentityCheck) -> (ChainComparison, MasterKeyBinding) {
    match &check.key_identity.as_ref().expect("a key identity").declaration {
        DeclarationStatus::Valid { chain, master_key, .. } => (*chain, *master_key),
        other => panic!("not valid: {other:?}"),
    }
}

/// Whoever makes a new identity publishes a declaration with it right after.
/// It is late only when that has not come for a while.
#[test]
fn a_contact_gets_a_minute_for_the_declaration_with_the_new_identity() {
    const MINUTE: i64 = 60_000;
    let user = home();
    let not_yet = || shows(fails("master_key_mismatch"), "new");
    let mut memory = Memory::default();
    let mut is_overdue_at = |fetched: Fetched, now: i64| {
        memory.check_at(&user, &fetched, now);
        memory.contact(user.clone(), None).is_overdue()
    };
    assert!(!is_overdue_at(declares(&[1], "old", 1), 0));
    for (now, is_overdue) in [
        (MINUTE, false),
        (2 * MINUTE - 1, false),
        (2 * MINUTE, true),
        (2 * MINUTE + 1, true),
    ] {
        assert_eq!(is_overdue_at(not_yet(), now), is_overdue, "{now}");
    }
    // The next time it gets another one, also when the clock was set back
    // since, and however long this device did not look.
    assert!(!is_overdue_at(declares(&[1], "new", 2), 3 * MINUTE));
    assert!(!is_overdue_at(not_yet(), 9 * MINUTE));
    assert!(!is_overdue_at(not_yet(), 5 * MINUTE));
    assert!(!is_overdue_at(not_yet(), 6 * MINUTE - 1));
    assert!(is_overdue_at(not_yet(), 6 * MINUTE));
    // Nothing else that is wrong with a declaration comes right by waiting.
    assert!(!is_overdue_at(shows(fails("bad_signature"), "new"), 7 * MINUTE));
    assert!(!is_overdue_at(not_yet(), 8 * MINUTE));

    // What the user decided somewhere else says nothing about it.
    assert!(is_overdue_at(not_yet(), 9 * MINUTE));
    memory.record(&user, &[1], "other", 10 * MINUTE);
    assert!(memory.contact(user, None).is_overdue());
}

// ---------------------------------------------------------------------------
// The notice of a contact that has replaced its key

fn look_again(user: &UserId) -> IdentityEvent {
    IdentityEvent::DevicesChanged { user_id: user.clone() }
}

/// Whether `check` says that the contact is making a new identity.
fn is_updating(check: &IdentityCheck) -> bool {
    let key_identity = check.key_identity.as_ref().expect("a key identity");
    let reason = "master_key_mismatch".to_owned();
    key_identity.declaration == DeclarationStatus::Invalid { reason }
}

/// From then on the profile has to show it. Until it was looked at again the
/// last check says that the contact is making a new identity, not that the
/// former declaration is a warning.
#[test]
fn a_contact_that_says_so_has_replaced_its_key() {
    const MINUTE: i64 = 60_000;
    let user = home();
    let before = declares(&[1], "old", 1);
    let mut heard = device(|memory| {
        memory.confirm(&user, &before).unwrap();
    });
    let events = heard.hear_at(&user, &[1, 2], 5 * MINUTE).unwrap();
    let last = heard.contact(user.clone(), None).last_check().unwrap();
    assert!(is_updating(&last));
    assert_eq!(last.master_key, Some(master("old")));
    assert_eq!(events, [IdentityEvent::ContactChanged(last), look_again(&user)]);
    assert!(!heard.contact(user.clone(), None).is_overdue());

    // The profile shows it: the user is asked.
    let mut looked = heard.clone();
    let after = declares(&[1, 2], "new", 2);
    let check = looked.check_at(&user, &after, 5 * MINUTE);
    assert_eq!(check.verdict(), IdentityVerdict::Changed);
    assert_eq!(
        declaration_of(&check),
        (ChainComparison::Extended, MasterKeyBinding::Changed)
    );
    assert_eq!(
        looked.confirm(&user, &after).unwrap().verdict(),
        IdentityVerdict::NoObjection
    );

    // It shows the former one: a server hides the new one.
    let mut looked = heard.clone();
    let check = looked.check_at(&user, &before, 5 * MINUTE);
    assert_eq!(check.verdict(), IdentityVerdict::Warning);
    assert_eq!(
        declaration_of(&check),
        (ChainComparison::Shorter, MasterKeyBinding::Accepted)
    );

    // It shows the new identity without its declaration: the minute that the
    // contact gets for that has begun with the notice.
    for (now, is_overdue) in [(6 * MINUTE - 1, false), (6 * MINUTE, true)] {
        let mut looked = heard.clone();
        assert!(is_updating(&looked.check_at(
            &user,
            &shows(fails("master_key_mismatch"), "new"),
            now
        )));
        assert_eq!(looked.contact(user.clone(), None).is_overdue(), is_overdue, "{now}");
    }
}

/// Once more, the one before, or the declaration that a check has found
/// already.
#[test]
fn a_notice_that_says_nothing_new_changes_nothing() {
    let user = home();
    let unconfirmed = device(|memory| {
        memory.check(&user, &declares(&[1, 2], "a", 1));
        memory.check(&user, &declares(&[1, 2, 3], "b", 2));
    });
    let heard = device(|memory| {
        memory.check(&user, &declares(&[1, 2], "a", 1));
        assert_eq!(memory.hear_at(&user, &[1, 2, 3], 2).unwrap().len(), 2);
    });
    for memory in [unconfirmed, heard] {
        // The last one goes another way than what the user accepted, as
        // whoever holds a replaced key can have it.
        for numbers in [&[1, 2, 3][..], &[1, 2], &[1], &[1, 9], &[1, 9, 3, 4]] {
            let mut after = memory.clone();
            assert_eq!(after.hear_at(&user, numbers, 3), Some(vec![]), "{numbers:?}");
            assert_eq!(after, memory, "{numbers:?}");
        }
    }
}

/// The current key has signed two replacements, so somebody else holds it.
#[test]
fn a_second_replacement_of_the_same_key_is_a_warning_at_once() {
    let user = home();
    let mut memory = device(|memory| {
        memory.check(&user, &declares(&[1], "old", 1));
        memory.check(&user, &declares(&[1, 2], "new", 2));
    });
    let events = memory.hear_at(&user, &[1, 9], 3).unwrap();
    let last = memory.contact(user.clone(), None).last_check().unwrap();
    assert_eq!(last.verdict(), IdentityVerdict::Warning);
    assert_eq!(declaration_of(&last).0, ChainComparison::Forked);
    assert_eq!(events, [IdentityEvent::ContactChanged(last), look_again(&user)]);

    // While the new identity is on its way, too.
    let mut memory = device(|memory| {
        memory.check(&user, &declares(&[1], "old", 1));
    });
    memory.hear_at(&user, &[1, 2], 2);
    memory.hear_at(&user, &[1, 9], 3);
    for numbers in [&[1][..], &[1, 2], &[1, 9]] {
        let check = memory.reads(&user, &declares(numbers, "new", 2));
        assert_eq!(check.verdict(), IdentityVerdict::Warning, "{numbers:?}");
    }
}

/// Only a look at the profile takes a warning away, and the minute of a
/// contact who makes a new identity does not begin again.
#[test]
fn no_notice_softens_a_warning() {
    let user = home();
    let warnings = [
        declares(&[1], "a", 1),
        declares(&[1, 9], "a", 1),
        declares(&[1, 2], "b", 0),
        shows(fails("bad_signature"), "a"),
        shows(Declared::Missing, "a"),
        shows(fails("master_key_mismatch"), "b"),
    ];
    for warning in warnings {
        let mut memory = device(|memory| {
            memory.confirm(&user, &declares(&[1, 2], "a", 1)).unwrap();
            assert_eq!(memory.check(&user, &warning).verdict(), IdentityVerdict::Warning);
        });
        let before = memory.clone();
        assert_eq!(memory.hear_at(&user, &[1, 2, 3], 9), Some(vec![look_again(&user)]));
        assert_eq!(memory.last, before.last, "{warning:?}");
        assert_ne!(memory.root, before.root);
    }
}

/// What a backup or a peer record brought back was not looked at yet, so there
/// is nothing that could be out of date.
#[test]
fn a_contact_that_was_not_checked_yet_is_looked_at() {
    let user = home();
    let old = device(|old| {
        old.confirm(&user, &declares(&[1, 2], "a", 1)).unwrap();
    });
    let recorded = device(|memory| memory.record(&user, &[1, 2], "a", 1));
    for mut memory in [old.backup(CREATED), recorded] {
        assert_eq!(memory.hear_at(&user, &[1, 2, 3], 9), Some(vec![look_again(&user)]));
        assert_eq!(memory.last, BTreeMap::new());
        let check = memory.reads(&user, &declares(&[1, 2], "a", 1));
        assert_eq!(declaration_of(&check).0, ChainComparison::Shorter);
    }
}

/// A notice is no first sight: nobody else signs it, and the user has not
/// asked about the account that it is of.
#[test]
fn nothing_is_heard_from_an_account_that_is_not_known() {
    let nothing = Memory::default();
    let elsewhere = device(|memory| {
        memory.check(&account_on("hs2"), &declares(&[1], "a", 1));
        memory.check(&home(), &declares(&[1], "b", 1));
    });
    let scanned = device(|memory| {
        memory.scan(&home(), &uses("a"), 1).unwrap();
    });
    for memory in [nothing, elsewhere, scanned] {
        let mut after = memory.clone();
        assert_eq!(after.hear_at(&home(), &[1, 2], 9), None);
        assert_eq!(after, memory);
    }
    let accepted = device(|memory| {
        memory.confirm(&regular(), &uses("a")).unwrap();
    });
    assert_eq!(accepted.clone().hear_at(&regular(), &[1, 2], 9), None);
}

/// What is remembered for a root ID, as this version writes it: backups
/// and later versions of the app have it.
#[test]
fn the_memory_of_a_root_id_stays_readable() {
    let [first, second, third] = ["first", "second", "third"].map(|key| IdentityPublicKey::new(key.to_owned()));
    let account = |server: &str, from| AccountMemory {
        user: UserId::new(format!("@alice:{server}")),
        master_key: MasterKey::new(server),
        ts: 1,
        from,
    };
    let seen = RootMemory {
        chain: KnownChain::Keys(vec![first.clone(), second.clone()]),
        chain_from: Source::Confirmed,
        pending: None,
        disputed: false,
        accounts: vec![account("a", Source::FirstSight), account("b", Source::Confirmed)],
    };
    let from_a_record = RootMemory {
        chain: KnownChain::End(ChainEnd {
            length: 1,
            key: second.clone(),
        }),
        chain_from: Source::Record { updated_ts: 2 },
        pending: Some(vec![first.clone(), second, third]),
        disputed: true,
        accounts: vec![
            account("a", Source::Record { updated_ts: 2 }),
            account("b", Source::InPerson),
        ],
    };
    let in_person = true;
    let from_a_backup = RootMemory {
        chain: KnownChain::Keys(vec![first]),
        chain_from: Source::Backup {
            created_ts: 3,
            in_person,
        },
        pending: None,
        disputed: false,
        accounts: vec![account(
            "a",
            Source::Backup {
                created_ts: 3,
                in_person: false,
            },
        )],
    };
    for (memory, text) in [
        (
            seen,
            concat!(
                r#"{"chain":{"keys":["first","second"]},"chain_from":{"kind":"confirmed"},"#,
                r#""pending":null,"disputed":false,"accounts":["#,
                r#"{"user":"@alice:a","master_key":"a","ts":1,"from":{"kind":"first_sight"}},"#,
                r#"{"user":"@alice:b","master_key":"b","ts":1,"from":{"kind":"confirmed"}}]}"#,
            ),
        ),
        (
            from_a_record,
            concat!(
                r#"{"chain":{"end":{"length":1,"key":"second"}},"chain_from":{"kind":"record","updated_ts":2},"#,
                r#""pending":["first","second","third"],"disputed":true,"accounts":["#,
                r#"{"user":"@alice:a","master_key":"a","ts":1,"from":{"kind":"record","updated_ts":2}},"#,
                r#"{"user":"@alice:b","master_key":"b","ts":1,"from":{"kind":"in_person"}}]}"#,
            ),
        ),
        (
            from_a_backup,
            concat!(
                r#"{"chain":{"keys":["first"]},"chain_from":{"kind":"backup","created_ts":3,"in_person":true},"#,
                r#""pending":null,"disputed":false,"accounts":["#,
                r#"{"user":"@alice:a","master_key":"a","ts":1,"#,
                r#""from":{"kind":"backup","created_ts":3,"in_person":false}}]}"#,
            ),
        ),
    ] {
        assert_eq!(serde_json::to_string(&memory).unwrap(), text);
        assert_eq!(serde_json::from_str::<RootMemory>(text).unwrap(), memory);
    }
}

// ---------------------------------------------------------------------------
// What a backup adds

/// A new phone reads every contact as the old one did.
#[test]
fn a_new_phone_remembers_what_the_backup_does() {
    let old = device(|old| {
        old.scan(&home(), &declares(&[1, 2], "a", 5), 0).unwrap();
        old.confirm(&account_on("hs2"), &declares(&[1, 2], "b", 6)).unwrap();
        old.check(&home(), &declares(&[1, 2, 3], "c", 7));
    });
    let (new, events) = Memory::default().with(&old.backup(CREATED));
    assert_eq!(events, []);
    for (user, fetched) in [
        (home(), declares(&[1, 2], "a", 5)),
        (home(), declares(&[1, 2, 3], "c", 7)),
        (home(), declares(&[1, 2, 4], "c", 7)),
        (home(), declares(&[1], "a", 4)),
        (account_on("hs2"), declares(&[1, 2], "b", 6)),
        (account_on("hs2"), declares(&[1, 2], "c", 6)),
        (account_on("hs3"), declares(&[1, 2], "d", 8)),
    ] {
        assert_eq!(new.reads(&user, &fetched), old.reads(&user, &fetched));
    }
    // The master key went out of use with the last check, so that was gone
    // from the old phone as well.
    assert!(!new.reads(&home(), &declares(&[1, 2], "a", 5)).verified_in_person);
    assert!(new.reads(&home(), &declares(&[1, 2], "a", 5)).accepted_in_person);
}

/// The server can show a new phone anything before the user imports the
/// backup. Afterwards that reads as if the backup had been there first.
#[test]
fn a_first_sight_gives_way_to_a_backup() {
    let old = device(|old| drop(old.confirm(&home(), &declares(&[1, 2], "a", 5)).unwrap()));
    for (shown, chain, master_key, verdict) in [
        // The key from before the rotation, by whoever has it.
        (
            declares(&[1], "z", 9),
            ChainComparison::Shorter,
            MasterKeyBinding::Changed,
            IdentityVerdict::Warning,
        ),
        (
            declares(&[1, 9], "z", 9),
            ChainComparison::Forked,
            MasterKeyBinding::Changed,
            IdentityVerdict::Warning,
        ),
        (
            declares(&[1, 2, 3], "c", 9),
            ChainComparison::Extended,
            MasterKeyBinding::Changed,
            IdentityVerdict::Changed,
        ),
        (
            declares(&[1, 2], "c", 9),
            ChainComparison::Same,
            MasterKeyBinding::Changed,
            IdentityVerdict::Changed,
        ),
        (
            declares(&[1, 2], "a", 5),
            ChainComparison::Same,
            MasterKeyBinding::Accepted,
            IdentityVerdict::NoObjection,
        ),
    ] {
        let mut new = Memory::default();
        assert_eq!(new.check(&home(), &shown).verdict(), IdentityVerdict::NoObjection);
        let (new, events) = new.with(&old.backup(CREATED));
        let check = new.reads(&home(), &shown);
        assert_eq!(declaration_of(&check), (chain, master_key));
        assert_eq!(check.verdict(), verdict);
        // The user hears of it, unless it is what was accepted.
        let heard = (verdict != IdentityVerdict::NoObjection).then_some(IdentityEvent::ContactChanged(check));
        assert_eq!(events, Vec::from_iter(heard));
    }
}

/// Two extensions that go different ways, one seen here and one there, are
/// a dispute as on one phone.
#[test]
fn what_was_seen_here_and_there_is_put_together() {
    let seeing = |numbers: &[u8]| {
        device(|memory| {
            memory.confirm(&home(), &declares(&[1, 2], "a", 5)).unwrap();
            memory.check(&home(), &declares(numbers, "b", 6));
        })
    };
    let forked = |memory: &Memory, numbers: &[u8]| {
        let check = memory.reads(&home(), &declares(numbers, "b", 6));
        declaration_of(&check).0 == ChainComparison::Forked
    };
    let (longer, _) = seeing(&[1, 2, 3]).with(&seeing(&[1, 2, 3, 4]).backup(CREATED));
    assert_eq!(longer.root.as_ref().unwrap().pending, Some(chain(&[1, 2, 3, 4])));
    assert!(!forked(&longer, &[1, 2, 3, 4]));
    let (disputed, _) = seeing(&[1, 2, 3]).with(&seeing(&[1, 2, 9]).backup(CREATED));
    assert!(forked(&disputed, &[1, 2, 3]) && forked(&disputed, &[1, 2, 9]));
    // Until the user scans the contact's phone here: then that is the one.
    let mut settled = seeing(&[1, 2, 3]);
    settled.scan(&home(), &declares(&[1, 2, 3], "b", 6), 0).unwrap();
    for elsewhere in [&[1, 2, 9][..], &[1, 2, 3, 4]] {
        let (joined, events) = settled.with(&seeing(elsewhere).backup(CREATED));
        assert_eq!((joined, events), (settled.clone(), vec![]));
    }
    // A longer chain that the user accepted elsewhere has been seen as well.
    let mut here = device(|here| drop(here.confirm(&home(), &declares(&[1, 2], "a", 5)).unwrap()));
    let elsewhere = device(|other| drop(other.confirm(&home(), &declares(&[1, 2, 3], "b", 6)).unwrap()));
    here = here.with(&elsewhere.backup(CREATED)).0;
    let check = here.reads(&home(), &declares(&[1, 2], "a", 5));
    assert_eq!(declaration_of(&check).0, ChainComparison::Shorter);
    let check = here.reads(&home(), &declares(&[1, 2, 3], "b", 6));
    assert_eq!(declaration_of(&check).0, ChainComparison::Extended);
}

/// The same here and there: of each, what says more.
#[test]
fn the_same_decision_counts_for_the_most_it_says() {
    let confirmed = |ts: i64| device(|memory| drop(memory.confirm(&home(), &declares(&[1, 2], "a", ts)).unwrap()));
    // The later declaration: an older one that binds another master key is
    // an old one shown again.
    for (here, there) in [(5, 7), (7, 5)] {
        let (joined, _) = confirmed(here).with(&confirmed(there).backup(CREATED));
        let check = joined.reads(&home(), &declares(&[1, 2], "b", 6));
        assert_eq!(declaration_of(&check).1, MasterKeyBinding::Replayed);
    }
    // The keys of a chain of which a record has only the end.
    let recorded = device(|new| new.record(&home(), &[1, 2], "a", CREATED + 1));
    let (joined, _) = recorded.with(&confirmed(5).backup(CREATED));
    assert_eq!(joined.root.unwrap().chain, KnownChain::Keys(chain(&[1, 2])));
    // Verified in person here or there.
    for user in [home(), regular()] {
        let shown = |master_key: &str, ts: i64| match root_id(&user) {
            Some(_) => declares(&[1], master_key, ts),
            None => uses(master_key),
        };
        let scanned = device(|memory| drop(memory.scan(&user, &shown("a", 5), 1).unwrap()));
        let confirmed = device(|memory| drop(memory.confirm(&user, &shown("a", 5)).unwrap()));
        for (here, there) in [(&scanned, &confirmed), (&confirmed, &scanned)] {
            let (joined, _) = here.with(&there.backup(CREATED));
            assert!(joined.reads(&user, &shown("b", 6)).accepted_in_person);
        }
        let (joined, _) = confirmed.with(&confirmed.backup(CREATED));
        assert!(!joined.reads(&user, &shown("b", 6)).accepted_in_person);
    }
}

/// What the user decided on this phone stays, and of what was decided
/// elsewhere the later one counts.
#[test]
fn the_later_decision_from_elsewhere_counts() {
    let old = device(|old| drop(old.confirm(&home(), &declares(&[1, 2], "a", 5)).unwrap()));
    let backup = old.backup(CREATED);
    let accepted = |memory: &Memory| {
        let root = memory.root.as_ref().unwrap();
        (root.chain.end(), root.account(&home()).unwrap().master_key.clone())
    };
    let of = |numbers: &[u8], master_key: &str| (chain_end(&chain(numbers)), master(master_key));

    for (updated_ts, kept) in [(CREATED - 1, of(&[1, 2], "a")), (CREATED + 1, of(&[1], "r"))] {
        let recorded = device(|new| new.record(&home(), &[1], "r", updated_ts));
        assert_eq!(accepted(&recorded.with(&backup).0), kept);
        // The record can come after the backup as well.
        let mut restored = Memory::default().with(&backup).0;
        restored.record(&home(), &[1], "r", updated_ts);
        assert_eq!(accepted(&restored), kept);
    }
    let here = device(|new| drop(new.confirm(&home(), &declares(&[1], "h", 5)).unwrap()));
    assert_eq!(accepted(&here.with(&backup).0), of(&[1], "h"));

    // Of two backups the later one, whichever comes first.
    let later = device(|later| drop(later.confirm(&home(), &declares(&[1, 2, 3], "c", 7)).unwrap()));
    let later = later.backup(CREATED + 1);
    for (first, second) in [(&backup, &later), (&later, &backup)] {
        let restored = Memory::default().with(first).0.with(second).0;
        assert_eq!(accepted(&restored), of(&[1, 2, 3], "c"));
    }

    // Of an account that is no key identity the same.
    let accepting = |master_key: &str| device(|memory| drop(memory.confirm(&regular(), &uses(master_key)).unwrap()));
    let accepted = |memory: &Memory| memory.accepted[&regular()].master_key.clone();
    let (earlier, later) = (accepting("a").backup(CREATED), accepting("c").backup(CREATED + 1));
    for (first, second) in [(&earlier, &later), (&later, &earlier)] {
        let restored = Memory::default().with(first).0.with(second).0;
        assert_eq!(accepted(&restored), master("c"));
    }
    assert_eq!(accepted(&accepting("h").with(&later).0), master("h"));
}

/// An account on another server that a server showed the old phone is not
/// taken for one that the user knows; one that the user accepted is.
#[test]
fn only_accepted_accounts_are_added() {
    let old = device(|old| {
        old.check(&home(), &declares(&[1, 2], "a", 5));
        old.confirm(&account_on("hs2"), &declares(&[1, 2], "b", 6)).unwrap();
    });
    let here =
        |numbers: &[u8]| device(|new| drop(new.confirm(&account_on("hs3"), &declares(numbers, "c", 7)).unwrap()));
    let accounts = |memory: &Memory| -> Vec<UserId> {
        let accounts = &memory.root.as_ref().unwrap().accounts;
        accounts.iter().map(|account| account.user.clone()).collect()
    };
    let (joined, _) = here(&[1, 2]).with(&old.backup(CREATED));
    assert_eq!(accounts(&joined), [account_on("hs2"), account_on("hs3")]);
    // None that was accepted with a chain that went another way.
    let (joined, _) = here(&[1, 9]).with(&old.backup(CREATED));
    assert_eq!(accounts(&joined), [account_on("hs3")]);
    // Of too many the oldest go, which are those of the backup.
    let known = |n: usize| account_on(&format!("known{n}"));
    let old = device(|old| {
        for n in 0..MAX_ACCOUNTS {
            old.confirm(&known(n), &declares(&[1, 2], "a", 5)).unwrap();
        }
    });
    let (joined, _) = here(&[1, 2]).with(&old.backup(CREATED));
    let expected: Vec<_> = (1..MAX_ACCOUNTS).map(known).chain([account_on("hs3")]).collect();
    assert_eq!(accounts(&joined), expected);
}

/// A key scanned from a key identity that had published nothing yet waits
/// for its first declaration on the new phone as well.
#[test]
fn a_scan_of_an_unbound_key_identity_comes_along() {
    let old = device(|old| drop(old.scan(&home(), &uses("a"), 2).unwrap()));
    let backup = old.backup(CREATED);
    let (mut new, _) = Memory::default().with(&backup);
    let check = new.check(&home(), &declares(&[1, 2, 3], "c", 7));
    assert_eq!(
        declaration_of(&check),
        (ChainComparison::Extended, MasterKeyBinding::Changed)
    );
    assert!(check.accepted_in_person);
    // The same when the new phone saw that declaration first.
    let seen = |numbers: &[u8]| device(|new| drop(new.check(&home(), &declares(numbers, "c", 7))));
    let (joined, _) = seen(&[1, 2, 3]).with(&backup);
    assert_eq!((&joined.root, &joined.scan), (&new.root, &None));
    // And when it goes past the key scanned.
    let (joined, _) = seen(&[1, 9]).with(&backup);
    let check = joined.reads(&home(), &declares(&[1, 9], "c", 7));
    assert_eq!(declaration_of(&check).0, ChainComparison::Forked);
}

/// The master key that was verified in person counts as such here while the
/// account uses it, and nothing else brings that back.
#[test]
fn verified_in_person_comes_along_while_it_is_used() {
    for user in [home(), regular()] {
        let shown = |master_key: &str, ts: i64| match root_id(&user) {
            Some(_) => declares(&[1], master_key, ts),
            None => uses(master_key),
        };
        let old = device(|old| drop(old.scan(&user, &shown("a", 5), 1).unwrap()));
        let backup = old.backup(CREATED);
        let verified = |memory: &Memory| memory.reads(&user, &shown("a", 5)).verified_in_person;
        let (new, _) = Memory::default().with(&backup);
        assert!(verified(&new));
        let (new, _) = device(|new| drop(new.check(&user, &shown("a", 5)))).with(&backup);
        assert!(verified(&new));
        // The account uses another one now.
        let (new, _) = device(|new| drop(new.check(&user, &shown("b", 6)))).with(&backup);
        assert!(!verified(&new));
        assert_eq!(new.reads(&user, &shown("b", 6)).verdict(), IdentityVerdict::Changed);
        // The user accepted another one since, here or elsewhere.
        let accepts_another = device(|new| drop(new.confirm(&user, &shown("b", 6)).unwrap()));
        let elsewhere = Memory::default().with(&accepts_another.backup(CREATED + 1)).0;
        for since in [accepts_another, elsewhere] {
            assert!(!verified(&since.with(&backup).0));
        }
    }
    // It was verified before there was a declaration, and the first one came
    // from another account: this one is still to be confirmed.
    let old = device(|old| {
        old.scan(&home(), &uses("a"), 1).unwrap();
        old.scan(&account_on("hs2"), &declares(&[1], "b", 5), 1).unwrap();
    });
    assert_eq!(old.in_person.len(), 2);
    let (new, _) = Memory::default().with(&old.backup(CREATED));
    assert_eq!(Vec::from_iter(new.in_person.keys()), [&account_on("hs2")]);
}

/// What no device writes is not taken.
#[test]
fn a_memory_that_cannot_be_one_is_left_out() {
    let sound = device(|old| drop(old.confirm(&home(), &declares(&[1, 2], "a", 5)).unwrap()));
    let sound = sound.root.unwrap();
    assert!(sound.clone().taken_over(&root(), CREATED).is_some());
    let other_root = account_id::root_id(&[2; 32]);
    assert_eq!(
        sound.clone().taken_over(&other_root, CREATED),
        None,
        "of another root ID"
    );
    let changed = |change: &dyn Fn(&mut RootMemory)| {
        let mut memory = sound.clone();
        change(&mut memory);
        memory.taken_over(&root(), CREATED)
    };
    let not_a_key = IdentityPublicKey::new("a");
    let too_long = MAX_ROTATIONS + 1;
    for (what, taken) in [
        ("no keys", changed(&|memory| memory.chain = KnownChain::Keys(vec![]))),
        (
            "another root key",
            changed(&|memory| memory.chain = KnownChain::Keys(chain(&[2]))),
        ),
        (
            "no key",
            changed(&|memory| memory.chain = KnownChain::Keys(vec![key(1), not_a_key.clone()])),
        ),
        (
            "too many keys",
            changed(&|memory| memory.chain = KnownChain::Keys(vec![key(1); too_long as usize + 1])),
        ),
        (
            "too long an end",
            changed(&|memory| {
                memory.chain = KnownChain::End(ChainEnd {
                    length: too_long,
                    key: key(2),
                });
            }),
        ),
        (
            "another extension",
            changed(&|memory| memory.pending = Some(chain(&[2, 3]))),
        ),
        ("no account", changed(&|memory| memory.accounts.clear())),
        (
            "too many accounts",
            changed(&|memory| memory.accounts = vec![memory.accounts[0].clone(); MAX_ACCOUNTS + 1]),
        ),
        (
            "another account",
            changed(&|memory| memory.accounts[0].user = regular()),
        ),
    ] {
        assert_eq!(taken, None, "{what}");
    }
    let scan = Scan {
        key: key(2),
        master_key: master("a"),
    };
    assert!(scan.clone().taken_over(&root()).is_some());
    assert_eq!(scan.clone().taken_over("a:b"), None);
    let scan = Scan { key: not_a_key, ..scan };
    assert_eq!(scan.taken_over(&root()), None);
}

// ---------------------------------------------------------------------------
// Whatever happens before

/// One contact and three devices of the user, which write backups and take
/// each other's.
struct Walk {
    rng: SeededRng,
    now: i64,
    devices: [Memory; 3],
    backups: Vec<Memory>,
}

impl Walk {
    fn below(&self, n: u64) -> u64 {
        self.rng.next_u64() % n
    }

    fn any<T: Clone>(&self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize].clone()
    }

    /// What the servers show of `user`: anything that somebody could have
    /// signed who holds some of its keys.
    fn fetched(&self, user: &UserId) -> Fetched {
        let master_key = self.any(&["a", "b", "c"]);
        let declaration = match self.below(10) {
            _ if root_id(user).is_none() => Declared::Missing,
            0 => Declared::Missing,
            1 => fails(self.any(&["bad_signature", "master_key_mismatch"])),
            _ => Declared::Valid {
                chain: chain(self.any(&[&[1u8][..], &[1, 2], &[1, 2, 3], &[1, 9], &[1, 2, 8]])),
                ts: self.below(5) as i64,
            },
        };
        Fetched {
            others_rechecked: self.below(2) == 0,
            ..shows(declaration, master_key)
        }
    }

    fn step(&mut self, users: &[UserId]) {
        self.now += 1;
        let now = self.now;
        let device = self.below(3) as usize;
        let user = self.any(users);
        let fetched = self.fetched(&user);
        let current = self.any(&[1u8, 2, 3]);
        let numbers: &[u8] = self.any(&[&[1u8][..], &[1, 2], &[1, 2, 3], &[1, 9]]);
        let master_key = self.any(&["a", "b", "c"]);
        let what = self.below(11);
        let memory = &mut self.devices[device];
        match what {
            0..=2 => drop(memory.check_at(&user, &fetched, now * 1_000)),
            // Nothing that can be accepted, or not in this way.
            3 | 4 => drop(memory.confirm(&user, &fetched)),
            5 => drop(memory.scan(&user, &fetched, current)),
            6 if root_id(&user).is_some() => memory.record(&user, numbers, master_key, now),
            6 | 7 => {
                let backup = memory.backup(now);
                let (same, events) = memory.with(&backup);
                assert_eq!((&same, events), (&*memory, vec![]), "its own backup adds nothing");
                self.backups.push(backup);
            }
            8 => self.hear(device, &user, numbers),
            _ => self.join(device, users),
        }
    }

    fn hear(&mut self, device: usize, user: &UserId, numbers: &[u8]) {
        let before = self.devices[device].clone();
        let memory = &mut self.devices[device];
        let events = memory.hear_at(user, numbers, self.now * 1_000).unwrap_or_default();
        assert_eq!(events.is_empty(), *memory == before);
        assert_eq!(memory.hear_at(user, numbers, self.now * 1_000).unwrap_or_default(), []);
        decisions_stay(&before, memory);
        let memory = &self.devices[device];
        for _ in 0..4 {
            let fetched = self.fetched(user);
            let [was, is] = [&before, memory].map(|memory| memory.reads(user, &fetched).verdict());
            assert!(
                is == was || is == IdentityVerdict::Warning,
                "nobody is trusted for a notice: {fetched:?}\n{before:#?}\n{memory:#?}"
            );
        }
    }

    fn join(&mut self, device: usize, users: &[UserId]) {
        if self.backups.is_empty() {
            return;
        }
        let backup = self.any(&self.backups);
        let before = &self.devices[device];
        let (after, events) = before.with(&backup);
        assert_eq!(after.with(&backup), (after.clone(), vec![]), "the second time");
        if *before == Memory::default() {
            let mut all = backup.clone();
            all.in_person
                .retain(|user, master_key| backup.accepted_master_key(user) == Some(&*master_key));
            assert_eq!(after, all, "nothing was here");
        }
        // The last checks still say what they say.
        for event in events {
            let IdentityEvent::ContactChanged(check) = event else {
                panic!("not of a check");
            };
            assert_eq!(after.contact(check.user_id.clone(), None).last_check(), Some(check));
        }
        let updating = |memory: &Memory| -> Vec<_> { memory.last.values().map(|last| last.updating).collect() };
        assert_eq!(updating(&after), updating(before));
        decisions_stay(before, &after);
        disputes_stay(before, &backup, &after);
        for user in users {
            for _ in 0..4 {
                let fetched = self.fetched(user);
                let [was, there, is] = [before, &backup, &after].map(|memory| memory.reads(user, &fetched));
                if is.verdict() == IdentityVerdict::NoObjection {
                    let (chain, account): (Vec<bool>, Vec<bool>) = [&was, &there].map(lets_through).into_iter().unzip();
                    assert!(
                        chain.contains(&true) && account.contains(&true),
                        "{user} {fetched:?}\n{before:#?}\n{backup:#?}\n{after:#?}"
                    );
                }
                assert!(was.verified_in_person || there.verified_in_person || !is.verified_in_person);
                // Of an account that is not known yet, the chain counts.
                let chain = [before, &backup].map(|memory| &memory.root);
                let chain = chain.into_iter().flatten().any(|root| root.chain_from.is_in_person());
                assert!(was.accepted_in_person || there.accepted_in_person || chain || !is.accepted_in_person);
            }
        }
        self.devices[device] = after;
    }
}

/// Whether what is remembered lets the chain that `check` was shown
/// through, and whether it does so with the master key of this account. One
/// device can know the one and the other device the other.
fn lets_through(check: &IdentityCheck) -> (bool, bool) {
    let Some(key_identity) = &check.key_identity else {
        let through = check.verdict() == IdentityVerdict::NoObjection;
        return (through, through);
    };
    let DeclarationStatus::Valid { chain, master_key, .. } = &key_identity.declaration else {
        return (false, false);
    };
    let known = !matches!(key_identity.accounts, KnownAccounts::Others { .. });
    (
        chain.is_trusted() && *chain != ChainComparison::Extended,
        known && matches!(master_key, MasterKeyBinding::New | MasterKeyBinding::Accepted),
    )
}

/// Two rotations that one key signed are not forgotten, here or there, until
/// the user verifies the contact in person here.
fn disputes_stay(before: &Memory, backup: &Memory, after: &Memory) {
    let disputed = |memory: &Memory| memory.root.as_ref().is_some_and(|root| root.disputed);
    let settled = match (&before.root, &before.scan) {
        (Some(root), _) => root.chain_from == Source::InPerson,
        (None, scan) => scan.is_some(),
    };
    if disputed(before) || disputed(backup) && !settled {
        assert!(
            disputed(after) || after.scan.is_some(),
            "{before:#?}\n{backup:#?}\n{after:#?}"
        );
    }
}

/// What the user decided on this device is there `after` as `before`.
fn decisions_stay(before: &Memory, after: &Memory) {
    let here = |from: Source| matches!(from, Source::Confirmed | Source::InPerson);
    for (user, accepted) in &before.accepted {
        if here(accepted.from) {
            assert_eq!(after.accepted[user].master_key, accepted.master_key);
        }
    }
    if before.scan.is_some() {
        assert_eq!(after.scan, before.scan);
    }
    let Some(root) = &before.root else {
        return;
    };
    if !here(root.chain_from) {
        return;
    }
    let joined = after.root.as_ref().expect("still remembered");
    assert_eq!(joined.chain, root.chain);
    for account in root.accounts.iter().filter(|account| here(account.from)) {
        assert_eq!(
            joined.account(&account.user).map(|account| &account.master_key),
            Some(&account.master_key)
        );
    }
}

/// However the devices came to remember what they do: a backup of the same
/// device adds nothing, the second time nothing changes, what the user
/// decided on a device stays, and nothing gets through that neither the
/// device nor the backup lets through.
#[test]
fn joining_keeps_its_promises_on_every_way() {
    for users in [vec![home(), account_on("hs2")], vec![regular()]] {
        for seed in 0..1_000 {
            let mut walk = Walk {
                rng: SeededRng::new(seed),
                now: 0,
                devices: Default::default(),
                backups: Vec::new(),
            };
            for _ in 0..30 {
                walk.step(&users);
            }
        }
    }
}
