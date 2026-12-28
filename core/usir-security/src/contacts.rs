// SPDX-License-Identifier: AGPL-3.0-only

//! What this device remembers about contacts, and how a check of one reads
//! against it (contracts/formats/identity.md, "更换链的记忆", "核对的结论").
//!
//! Only decisions, no input or output: [`Contact`] is everything that a
//! check, a confirmation, a verification in person or a peer record of one
//! account reads and changes. The provider
//! ([`DeviceIdentity`](crate::provider::DeviceIdentity)) loads it from the
//! archive, lets it change here, and writes back what changed in one
//! transaction.
//!
//! What a check fetched is kept with its declaration already checked, so
//! that the last check can be read again against what is remembered later:
//! whether the signatures hold does not depend on it.
//!
//! [`Memory`] is everything remembered about one contact, on whatever
//! server, for adding what a backup remembers.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    AccountKind, ChainComparison, ChainEnd, DeclarationStatus, IdentityCheck, IdentityEvent, IdentityPublicKey,
    IdentityVerdict, KeyIdentityCheck, KnownAccounts, MAX_ROTATIONS, MasterKeyBinding, RecordOutcome, RecordedIdentity,
    ScannedIdentity, ShownIdentity, codes,
};
use usir_types::{ErrorKind, MasterKey, Result, Timestamp, UserId, UsirError};

use crate::declaration::DeclarationError;
use crate::{account_id, b64};

/// The most accounts remembered for one root ID; the oldest goes first.
const MAX_ACCOUNTS: usize = 8;

/// How long a contact that has another master key now gets to publish a
/// declaration with it, before the one with the former key is a warning
/// (`identity.md`, "核对的结论").
const UPDATE_TIME: Duration = Duration::from_secs(60);

/// What the account ID of `user` says it is (`account-id.md`).
pub(crate) fn account_kind(user: &UserId) -> AccountKind {
    match account_id::parse(user.as_str()) {
        Ok(id) => match id.kind {
            account_id::AccountKind::Regular => AccountKind::Regular,
            account_id::AccountKind::Key => AccountKind::Key,
        },
        Err(_) => AccountKind::Other,
    }
}

/// The root ID of a key identity's account: the 32 characters of its
/// account ID. `None` for every other account.
pub(crate) fn root_id(user: &UserId) -> Option<&str> {
    account_id::parse(user.as_str())
        .ok()
        .filter(|id| id.kind == account_id::AccountKind::Key)
        .map(|id| id.id_part)
}

/// Where something remembered came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
enum Source {
    /// The first sight of the root ID on this device.
    FirstSight,
    /// A peer record written at `updated_ts`.
    Record { updated_ts: i64 },
    /// The user confirmed it on this device.
    Confirmed,
    /// The user verified it in person on this device, or verified it
    /// elsewhere and confirmed the same here.
    InPerson,
    /// The user confirmed it on another device, or verified it in person
    /// there, and it came with a backup written at `created_ts`. The backup
    /// may be old: a later record counts for more.
    Backup { created_ts: i64, in_person: bool },
}

impl Source {
    /// Whether a peer record written at `updated_ts` that disagrees replaces
    /// what came from here.
    fn yields_to_record(self, updated_ts: i64) -> bool {
        Self::Record { updated_ts }.counts_for_more_than(self)
    }

    fn is_in_person(self) -> bool {
        matches!(self, Self::InPerson | Self::Backup { in_person: true, .. })
    }

    /// The user accepted it, here or on another device. A first sight is
    /// only what a server showed.
    fn is_decision(self) -> bool {
        self != Self::FirstSight
    }

    /// Whether what came from here replaces what came from `other` when they
    /// disagree. What the user decided on this device stays, whatever comes
    /// from elsewhere; of the rest the later one counts, and a first sight
    /// for nothing.
    fn counts_for_more_than(self, other: Self) -> bool {
        let rank = |source: Self| match source {
            Self::FirstSight => (0, 0),
            Self::Record { updated_ts: ts } | Self::Backup { created_ts: ts, .. } => (1, ts),
            Self::Confirmed | Self::InPerson => (2, 0),
        };
        rank(self) > rank(other)
    }

    /// Where something came from that came from here and from `other` alike:
    /// confirming takes nothing from what was verified in person.
    fn and(self, other: Self) -> Self {
        let (more, less) = if other.counts_for_more_than(self) {
            (other, self)
        } else {
            (self, other)
        };
        match more {
            _ if !less.is_in_person() => more,
            Self::Record { updated_ts: ts } | Self::Backup { created_ts: ts, .. } => Self::Backup {
                created_ts: ts,
                in_person: true,
            },
            Self::FirstSight | Self::Confirmed | Self::InPerson => Self::InPerson,
        }
    }

    /// The same for the device that takes it over from a backup written at
    /// `created_ts`.
    fn taken_over(self, created_ts: i64) -> Self {
        match self {
            Self::Confirmed | Self::InPerson => Self::Backup {
                created_ts,
                in_person: self == Self::InPerson,
            },
            Self::FirstSight | Self::Record { .. } | Self::Backup { .. } => self,
        }
    }
}

/// The accepted chain of a root ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum KnownChain {
    /// A chain from a valid declaration, root key first, never empty.
    Keys(Vec<IdentityPublicKey>),
    /// Only the end, from a peer record.
    End(ChainEnd),
}

fn chain_end(keys: &[IdentityPublicKey]) -> ChainEnd {
    let key = keys.last().expect("a chain has its root key").clone();
    ChainEnd {
        length: rotations(keys),
        key,
    }
}

fn rotations(keys: &[IdentityPublicKey]) -> u32 {
    u32::try_from(keys.len() - 1).unwrap_or(u32::MAX)
}

impl KnownChain {
    /// The number of rotations.
    fn length(&self) -> u32 {
        match self {
            Self::Keys(keys) => rotations(keys),
            Self::End(end) => end.length,
        }
    }

    fn end(&self) -> ChainEnd {
        match self {
            Self::Keys(keys) => chain_end(keys),
            Self::End(end) => end.clone(),
        }
    }

    /// How `presented` compares: `Same`, `Extended`, `Shorter` or `Forked`.
    fn compare(&self, presented: &[IdentityPublicKey]) -> ChainComparison {
        match self {
            Self::Keys(known) if presented == known.as_slice() => ChainComparison::Same,
            Self::Keys(known) if presented.starts_with(known) => ChainComparison::Extended,
            Self::Keys(known) if known.starts_with(presented) => ChainComparison::Shorter,
            Self::Keys(_) => ChainComparison::Forked,
            Self::End(end) => match presented.get(end.length as usize) {
                None => ChainComparison::Shorter,
                Some(key) if *key != end.key => ChainComparison::Forked,
                Some(_) if rotations(presented) == end.length => ChainComparison::Same,
                Some(_) => ChainComparison::Extended,
            },
        }
    }

    /// Whether the chain has `end.key` after `end.length` rotations, as far
    /// as it can tell: a longer end alone cannot say, and counts.
    fn agrees_with(&self, end: &ChainEnd) -> bool {
        match self {
            Self::Keys(keys) => keys.get(end.length as usize) == Some(&end.key),
            Self::End(known) => known.length > end.length || *known == *end,
        }
    }

    /// How another accepted chain compares, as [`Self::compare`] says. Of a
    /// chain whose keys are not known, one that is longer than the other
    /// counts as an extension: nothing tells.
    fn compare_known(&self, other: &Self) -> ChainComparison {
        let end = match other {
            Self::Keys(keys) => return self.compare(keys),
            Self::End(end) => end,
        };
        match end.length.cmp(&self.length()) {
            Ordering::Greater => ChainComparison::Extended,
            _ if !self.agrees_with(end) => ChainComparison::Forked,
            Ordering::Equal => ChainComparison::Same,
            Ordering::Less => ChainComparison::Shorter,
        }
    }

    /// Whether the keys can be ones: not a chain without its root key, and no
    /// longer than one can be.
    fn is_sound(&self, root_id: &str) -> bool {
        match self {
            Self::Keys(keys) => are_keys_of(keys, root_id),
            Self::End(end) => end.length <= MAX_ROTATIONS && key_bytes(&end.key).is_some(),
        }
    }
}

fn key_bytes(key: &IdentityPublicKey) -> Option<[u8; 32]> {
    b64::decode_array(key.as_str())
}

/// Whether `keys` can be a chain of the key identity `root_id`: whoever
/// remembered it had checked its signatures.
fn are_keys_of(keys: &[IdentityPublicKey], root_id: &str) -> bool {
    let root_key = keys.first().and_then(key_bytes);
    root_key.is_some_and(|root_key| account_id::root_id(&root_key) == root_id)
        && keys.len() <= MAX_ROTATIONS as usize + 1
        && keys.iter().all(|key| key_bytes(key).is_some())
}

/// The master key and `ts` accepted for an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AccountMemory {
    user: UserId,
    master_key: MasterKey,
    ts: i64,
    from: Source,
}

impl AccountMemory {
    /// How `master_key`, bound by a valid declaration made at `ts` whose
    /// chain compares as `comparison`, compares with the accepted one.
    fn binding(&self, comparison: ChainComparison, master_key: &MasterKey, ts: i64) -> MasterKeyBinding {
        if self.master_key == *master_key {
            MasterKeyBinding::Accepted
        } else if comparison == ChainComparison::Extended || ts > self.ts {
            MasterKeyBinding::Changed
        } else {
            MasterKeyBinding::Replayed
        }
    }
}

/// What is remembered for a root ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RootMemory {
    /// The accepted chain.
    chain: KnownChain,
    chain_from: Source,
    /// The longest extension of the accepted chain seen but not confirmed.
    pending: Option<Vec<IdentityPublicKey>>,
    /// Two extensions seen went different ways: a key signed two different
    /// rotations. Only verifying in person ends it.
    disputed: bool,
    /// The accounts the root ID is known from, oldest first.
    accounts: Vec<AccountMemory>,
}

/// What seeing a valid declaration changes in what is remembered.
enum Effect {
    /// The first sight of the root ID, or of its first declaration after an
    /// unbound key identity was verified in person.
    Remember(RootMemory),
    /// A longer extension of the accepted chain, not confirmed.
    Seen(Vec<IdentityPublicKey>),
    /// An extension that goes another way than the one seen before.
    Dispute,
}

impl RootMemory {
    fn new(chain: KnownChain, from: Source) -> Self {
        Self {
            chain,
            chain_from: from,
            pending: None,
            disputed: false,
            accounts: Vec::new(),
        }
    }

    fn account(&self, user: &UserId) -> Option<&AccountMemory> {
        self.accounts.iter().find(|account| account.user == *user)
    }

    /// The end of the accepted chain.
    pub(crate) fn accepted(&self) -> ChainEnd {
        self.chain.end()
    }

    /// The current key of the accepted chain, when the master key accepted with
    /// it for the account `user` is `master_key`.
    pub(crate) fn current_key_with(&self, user: &UserId, master_key: &MasterKey) -> Option<[u8; 32]> {
        self.account(user).filter(|known| known.master_key == *master_key)?;
        key_bytes(&self.accepted().key)
    }

    /// The accounts the root ID is known from when `user` is none of them.
    pub(crate) fn others_than(&self, user: &UserId) -> Vec<UserId> {
        match self.account(user) {
            Some(_) => Vec::new(),
            None => self.accounts.iter().map(|account| account.user.clone()).collect(),
        }
    }

    fn set_account(&mut self, user: &UserId, master_key: &MasterKey, ts: i64, from: Source) {
        let known = self.account(user).filter(|account| account.master_key == *master_key);
        let from = known.map_or(from, |account| account.from.and(from));
        self.accounts.retain(|account| account.user != *user);
        if self.accounts.len() >= MAX_ACCOUNTS {
            self.accounts.remove(0);
        }
        self.accounts.push(AccountMemory {
            user: user.clone(),
            master_key: master_key.clone(),
            ts,
            from,
        });
    }

    /// Accepts `chain` from `from`, keeping only a pending extension that
    /// still extends it.
    fn accept(&mut self, chain: &[IdentityPublicKey], from: Source) {
        let chain_from = if self.chain.compare(chain) == ChainComparison::Same {
            self.chain_from.and(from)
        } else {
            from
        };
        self.chain = KnownChain::Keys(chain.to_vec());
        self.chain_from = chain_from;
        self.pending
            .take_if(|pending| !(pending.len() > chain.len() && pending.starts_with(chain)));
    }

    /// Compares a presented chain with the accepted chain and the pending
    /// extension, and says what seeing it changes.
    fn compare(&self, presented: &[IdentityPublicKey]) -> (ChainComparison, Option<Effect>) {
        let base = self.chain.compare(presented);
        if matches!(base, ChainComparison::Shorter | ChainComparison::Forked) {
            return (base, None);
        }
        if self.disputed {
            return (ChainComparison::Forked, None);
        }
        match &self.pending {
            Some(pending) if pending.len() > presented.len() && pending.starts_with(presented) => {
                (ChainComparison::Shorter, None)
            }
            Some(pending) if presented.starts_with(pending) => {
                let longer = presented.len() > pending.len();
                (base, longer.then(|| Effect::Seen(presented.to_vec())))
            }
            Some(_) => (ChainComparison::Forked, Some(Effect::Dispute)),
            None if base == ChainComparison::Extended => (base, Some(Effect::Seen(presented.to_vec()))),
            None => (base, None),
        }
    }

    /// Remembers that `chain` was seen, when that says more than what is
    /// remembered. Answers whether it does.
    fn see(&mut self, chain: &[IdentityPublicKey]) -> bool {
        match self.compare(chain).1 {
            Some(Effect::Seen(longer)) => self.pending = Some(longer),
            Some(Effect::Dispute) => self.disputed = true,
            Some(Effect::Remember(_)) | None => return false,
        }
        true
    }

    /// The first memory of the root ID of an unbound key identity that was
    /// verified in person: `user` shows a declaration of `chain` now, made at
    /// `ts`, that binds the master key `bound`. `None` when the chain does not
    /// have the key that was scanned.
    fn after_scan(scan: &Scan, user: &UserId, chain: &[IdentityPublicKey], bound: &MasterKey, ts: i64) -> Option<Self> {
        let position = chain.iter().position(|key| *key == scan.key)?;
        let mut memory = Self::new(KnownChain::Keys(chain[..=position].to_vec()), Source::InPerson);
        let accepted_ts = if position + 1 == chain.len() && *bound == scan.master_key {
            ts
        } else {
            0
        };
        memory.set_account(user, &scan.master_key, accepted_ts, Source::InPerson);
        Some(memory)
    }

    /// Adds what the user's own backup remembers, `backup`
    /// (contracts/formats/backup.md, "联系人的记忆").
    ///
    /// What the user decided on this device stays, and of what they decided
    /// elsewhere the later one counts. What was only seen, here or there, is
    /// then read against that: a first sight on this device as if the backup
    /// had been here before it.
    fn join(self, backup: Self) -> Self {
        // Verifying in person on this device has settled which chain is the
        // contact's, whatever was seen elsewhere.
        let settled = self.chain_from == Source::InPerson;
        let relation = self.chain.compare_known(&backup.chain);
        let from_backup = if self.chain_from.is_decision() {
            relation != ChainComparison::Same && backup.chain_from.counts_for_more_than(self.chain_from)
        } else {
            true
        };
        let (mut memory, other) = if from_backup { (backup, self) } else { (self, backup) };
        if relation == ChainComparison::Same {
            memory.chain_from = memory.chain_from.and(other.chain_from);
            if let (KnownChain::End(_), KnownChain::Keys(_)) = (&memory.chain, &other.chain) {
                memory.chain = other.chain.clone();
            }
        }

        // What was accepted with a chain that went another way says nothing
        // about this one, and an account that was only seen is for the user
        // to look at.
        let mut more = Vec::new();
        for account in other.accounts {
            if relation == ChainComparison::Forked {
                break;
            }
            match memory.accounts.iter_mut().find(|known| known.user == account.user) {
                Some(known) if known.master_key == account.master_key => {
                    known.ts = known.ts.max(account.ts);
                    known.from = known.from.and(account.from);
                }
                Some(known) if account.from.counts_for_more_than(known.from) => *known = account,
                None if account.from.is_decision() => more.push(account),
                Some(_) | None => {}
            }
        }
        // Oldest first: those of the backup.
        let place = if from_backup { memory.accounts.len() } else { 0 };
        memory.accounts.splice(place..place, more);
        let too_many = memory.accounts.len().saturating_sub(MAX_ACCOUNTS);
        memory.accounts.drain(..too_many);

        if !settled {
            if let KnownChain::Keys(keys) = &other.chain {
                memory.see(keys);
            }
            if let Some(pending) = &other.pending {
                memory.see(pending);
            }
            memory.disputed |= other.disputed;
        }
        memory
    }

    /// The same for the device that takes it over from a backup written at
    /// `created_ts`, where it was remembered for `root_id`. `None` when no
    /// device remembers such a thing.
    pub(crate) fn taken_over(mut self, root_id: &str, created_ts: i64) -> Option<Self> {
        let sound = self.chain.is_sound(root_id)
            && self.pending.iter().all(|pending| are_keys_of(pending, root_id))
            && (1..=MAX_ACCOUNTS).contains(&self.accounts.len())
            && self
                .accounts
                .iter()
                .all(|account| self::root_id(&account.user) == Some(root_id));
        if !sound {
            return None;
        }
        self.chain_from = self.chain_from.taken_over(created_ts);
        for account in &mut self.accounts {
            account.from = account.from.taken_over(created_ts);
        }
        Some(self)
    }

    /// Adds what the user's own backup remembers when that is only a key
    /// scanned in person: nothing was published then.
    fn join_scan(self, scan: Scan) -> (Option<Self>, Option<Scan>) {
        if self.chain_from.is_decision() {
            return (Some(self), None);
        }
        // What was first seen here is the first declaration after the scan.
        let KnownChain::Keys(chain) = &self.chain else {
            return (None, Some(scan));
        };
        let memory = self
            .accounts
            .first()
            .and_then(|account| Self::after_scan(&scan, &account.user, chain, &account.master_key, account.ts));
        let Some(mut memory) = memory else {
            return (None, Some(scan));
        };
        memory.see(chain);
        if let Some(pending) = &self.pending {
            memory.see(pending);
        }
        memory.disputed |= self.disputed;
        (Some(memory), None)
    }

    /// Replaces the accepted chain with the record's end, written at
    /// `updated_ts`. Keys seen beyond it that agree with it are an extension
    /// seen but not confirmed, as if the record had been read before the
    /// check.
    fn take_record(&mut self, end: &ChainEnd, from: Source) {
        let length = end.length as usize;
        let extends = |chain: &Vec<IdentityPublicKey>| chain.len() > length + 1 && chain[length] == end.key;
        let beyond = match &self.chain {
            KnownChain::Keys(keys) if extends(keys) => Some(keys.clone()),
            _ => None,
        };
        self.chain = match &beyond {
            Some(keys) => KnownChain::Keys(keys[..=length].to_vec()),
            None => KnownChain::End(end.clone()),
        };
        self.chain_from = from;
        if !self.pending.as_ref().is_some_and(extends) {
            self.pending = beyond;
        }
    }
}

/// The current key scanned in person from an unbound key identity, and the
/// master key scanned with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Scan {
    key: IdentityPublicKey,
    master_key: MasterKey,
}

impl Scan {
    /// The same for the device that takes it over from a backup, where it was
    /// scanned of `root_id`. `None` when that is no root ID, or no key.
    pub(crate) fn taken_over(self, root_id: &str) -> Option<Self> {
        let account = UserId::new(format!("@k{root_id}:any"));
        let sound = self::root_id(&account) == Some(root_id) && key_bytes(&self.key).is_some();
        sound.then_some(self)
    }
}

/// What the user scanned last on the contact's own phone, when that was not
/// what the account showed: some server puts in another identity, or the code
/// was not the present one. Kept until a scan fits, the user confirms what the
/// account shows, or the account shows this.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mismatch {
    master_key: MasterKey,
    /// The current key, of a key identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<IdentityPublicKey>,
    /// Scanned here, or on the phone that wrote a backup.
    from: Source,
}

impl Mismatch {
    /// Whether the account shows what was scanned. `None` for a key identity
    /// that uses the master key scanned while its declaration is missing or
    /// fails: that speaks for itself, and says nothing about the current key.
    fn fits(&self, fetched: &Fetched) -> Option<bool> {
        if fetched.master_key.as_ref() != Some(&self.master_key) {
            return Some(false);
        }
        let Some(key) = &self.key else { return Some(true) };
        fetched.valid().map(|(chain, _, _)| chain.last() == Some(key))
    }

    /// The same for the device that takes it over from a backup written at
    /// `created_ts`, where it was scanned of `user`. `None` when no device
    /// remembers such a thing.
    pub(crate) fn taken_over(mut self, user: &UserId, created_ts: i64) -> Option<Self> {
        let sound = match &self.key {
            Some(key) => root_id(user).is_some() && key_bytes(key).is_some(),
            None => root_id(user).is_none(),
        };
        self.from = self.from.taken_over(created_ts);
        (sound && self.from.is_in_person()).then_some(self)
    }
}

/// The master key that the user accepted last for an account that is no key
/// identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Accepted {
    master_key: MasterKey,
    /// Confirmed or verified in person.
    from: Source,
}

impl Accepted {
    /// The same for the device that takes it over from a backup written at
    /// `created_ts`.
    pub(crate) fn taken_over(mut self, created_ts: i64) -> Self {
        self.from = self.from.taken_over(created_ts);
        self
    }
}

/// What a device remembers about one contact: a key identity with all of its
/// accounts, or one other account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Memory {
    pub(crate) root: Option<RootMemory>,
    pub(crate) scan: Option<Scan>,
    /// For the account of a contact that is no key identity.
    pub(crate) accepted: BTreeMap<UserId, Accepted>,
    pub(crate) in_person: BTreeMap<UserId, MasterKey>,
    pub(crate) mismatch: BTreeMap<UserId, Mismatch>,
    /// The last check of each account. A backup has none.
    pub(crate) last: BTreeMap<UserId, Checked>,
}

impl Memory {
    /// This with what the user's own backup remembers about the contact, and
    /// what the last checks say with it that they do not say without. The
    /// same backup once more changes nothing.
    pub(crate) fn join(&self, backup: Self, signer: Option<&Signer>) -> (Self, Vec<IdentityEvent>) {
        let mut memory = self.clone();
        for (user, theirs) in &backup.mismatch {
            // It asks the user once more than it has to, when they have gone
            // on elsewhere in spite of it. Nothing tells which was later.
            let is_later = |mine: &Mismatch| theirs.from.counts_for_more_than(mine.from);
            if !self.is_decided_here(user) && memory.mismatch.get(user).is_none_or(is_later) {
                memory.mismatch.insert(user.clone(), theirs.clone());
            }
        }
        (memory.root, memory.scan) = match (memory.root, memory.scan, backup.root, backup.scan) {
            (None, None, root, scan) => (root, scan),
            // The user scanned it on this device: that says more.
            (root, Some(scan), _, _) => (root, Some(scan)),
            (Some(mine), None, Some(theirs), _) => (Some(mine.join(theirs)), None),
            (Some(mine), None, None, Some(scan)) => mine.join_scan(scan),
            (root, None, None, None) => (root, None),
        };
        for (user, theirs) in backup.accepted {
            match memory.accepted.get_mut(&user) {
                Some(mine) if mine.master_key == theirs.master_key => mine.from = mine.from.and(theirs.from),
                // The user decided on this device, or the later backup counts.
                Some(mine) if theirs.from.counts_for_more_than(mine.from) => *mine = theirs,
                Some(_) => {}
                None => drop(memory.accepted.insert(user, theirs)),
            }
        }
        for (user, master_key) in backup.in_person {
            // Of a master key that the account does not use any more, or
            // that the user went away from, it says nothing: whoever has it
            // could bring it back.
            let uses_it = memory
                .last
                .get(&user)
                .is_none_or(|last| last.fetched.master_key.as_ref() == Some(&master_key));
            // Nor does it without the scan that did not fit there afterwards.
            let since = backup.mismatch.get(&user);
            let is_whole = since.is_none() || since == memory.mismatch.get(&user);
            if uses_it && is_whole && memory.accepted_master_key(&user) == Some(&master_key) {
                memory.in_person.entry(user).or_insert(master_key);
            }
        }
        let mut events = Vec::new();
        for (user, last) in &self.last {
            let before = self.contact(user.clone(), signer).reread(&last.fetched);
            let mut contact = memory.contact(user.clone(), signer);
            let check = contact.reread(&last.fetched);
            // What else happened since the last check, the next one says.
            if substance(&check) != substance(&before) {
                events.extend(contact.keep_check(last.fetched.clone(), last.updating, &check));
                memory.last.extend(contact.last.map(|last| (contact.user, last)));
            }
        }
        (memory, events)
    }

    /// Whether the user confirmed `user` on this device, or verified it in
    /// person.
    fn is_decided_here(&self, user: &UserId) -> bool {
        let from = match &self.root {
            Some(root) => root.account(user).map(|account| account.from),
            None => self.accepted.get(user).map(|accepted| accepted.from),
        };
        self.scan.is_some() || matches!(from, Some(Source::Confirmed | Source::InPerson))
    }

    /// The master key that counts as accepted for `user`.
    fn accepted_master_key(&self, user: &UserId) -> Option<&MasterKey> {
        match (&self.root, &self.scan) {
            (Some(root), _) => root.account(user).map(|account| &account.master_key),
            (None, Some(scan)) => Some(&scan.master_key),
            (None, None) => self.accepted.get(user).map(|accepted| &accepted.master_key),
        }
    }

    /// What a check of `user` reads.
    fn contact(&self, user: UserId, signer: Option<&Signer>) -> Contact {
        Contact {
            root: self.root.clone(),
            scan: self.scan.clone(),
            in_person: self.in_person.get(&user).cloned(),
            accepted: self.accepted.get(&user).cloned(),
            mismatch: self.mismatch.get(&user).cloned(),
            last: self.last.get(&user).cloned(),
            signer: signer.cloned(),
            user,
        }
    }
}

/// Which contact a [`Memory`] is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ContactKey {
    /// The key identity with this root ID.
    Root(String),
    /// This account, which is no key identity's.
    Account(UserId),
}

impl ContactKey {
    pub(crate) fn of(user: &UserId) -> Self {
        match root_id(user) {
            Some(root) => Self::Root(root.to_owned()),
            None => Self::Account(user.clone()),
        }
    }
}

/// The declaration in a profile, checked against the master key fetched with
/// it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub(crate) enum Declared {
    /// The profile has none.
    Missing,
    /// It fails with this reason code of `identity.md`.
    Invalid { reason: String },
    /// It passes: the keys of its chain, root key first, and its `ts`. It
    /// binds the master key fetched with it.
    Valid { chain: Vec<IdentityPublicKey>, ts: i64 },
}

impl Declared {
    pub(crate) fn invalid(error: DeclarationError) -> Self {
        Self::Invalid {
            reason: error.code().to_owned(),
        }
    }

    /// It names another master key than the account uses.
    pub(crate) fn of_another_key() -> Self {
        Self::invalid(DeclarationError::MasterKeyMismatch)
    }
}

/// The identity of the logged-in account whose private keys this device
/// holds: the one its user signatures are from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Signer {
    pub(crate) master_key: MasterKey,
    /// The current key, on the device of a key identity. Once it has rotated
    /// its key, whoever holds the old seed signs users as well, although
    /// cross-signing is reset only later.
    pub(crate) current_key: Option<IdentityPublicKey>,
}

/// What a check of an account fetched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fetched {
    pub(crate) master_key: Option<MasterKey>,
    /// Who signed it with the logged-in account's user-signing key, as the
    /// SDK found.
    pub(crate) verified_by: Option<Signer>,
    /// `Missing` for an account that is no key identity.
    pub(crate) declaration: Declared,
    /// The accounts the root ID was known from could all be checked first.
    pub(crate) others_rechecked: bool,
}

impl Fetched {
    /// The declaration, when it is valid: the keys of its chain, the master
    /// key it binds and its `ts`.
    fn valid(&self) -> Option<(&[IdentityPublicKey], &MasterKey, i64)> {
        match &self.declaration {
            Declared::Valid { chain, ts } => Some((chain, self.master_key.as_ref()?, *ts)),
            _ => None,
        }
    }

    /// Whether the declaration names another master key than the account
    /// uses.
    fn names_another_key(&self) -> bool {
        self.declaration == Declared::of_another_key()
    }
}

/// The last check of an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checked {
    fetched: Fetched,
    /// What the check said then ([`substance`]), to tell a change.
    said: String,
    /// While the declaration names another master key than the account uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updating: Option<Updating>,
}

/// An account whose declaration names another master key than it uses. That of
/// every contact does so for some seconds, when it makes a new identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Updating {
    /// When this device first found that.
    since: Timestamp,
    /// It still did after [`UPDATE_TIME`].
    is_overdue: bool,
}

/// What this device remembers that a check of `user` reads or changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Contact {
    pub(crate) user: UserId,
    /// For a key identity, what is remembered for its root ID.
    pub(crate) root: Option<RootMemory>,
    /// For a key identity that was unbound when the user verified it in
    /// person, what was scanned, until a declaration is seen.
    pub(crate) scan: Option<Scan>,
    /// The master key the user verified in person, while the account uses
    /// it.
    pub(crate) in_person: Option<MasterKey>,
    /// For an account that is no key identity, what the user accepted last,
    /// whatever the account uses now. For a key identity `root` holds it.
    pub(crate) accepted: Option<Accepted>,
    /// What the user scanned after that and did not fit.
    pub(crate) mismatch: Option<Mismatch>,
    pub(crate) last: Option<Checked>,
    /// Not remembered but so now: the identity whose user signatures count.
    pub(crate) signer: Option<Signer>,
}

impl Contact {
    /// An account nothing is remembered about.
    pub(crate) fn new(user: UserId) -> Self {
        Self {
            user,
            root: None,
            scan: None,
            in_person: None,
            accepted: None,
            mismatch: None,
            last: None,
            signer: None,
        }
    }

    /// What was fetched, against what is remembered now, and what seeing it
    /// changes.
    fn read(&self, fetched: &Fetched) -> (DeclarationStatus, Option<Effect>) {
        let Some((chain, bound, ts)) = fetched.valid() else {
            let status = match &fetched.declaration {
                Declared::Invalid { reason } => DeclarationStatus::Invalid { reason: reason.clone() },
                _ => DeclarationStatus::Missing,
            };
            return (status, None);
        };
        let status = |chain_comparison, master_key| DeclarationStatus::Valid {
            chain: chain_comparison,
            presented: chain_end(chain),
            ts,
            master_key,
        };
        if let Some(memory) = &self.root {
            let (comparison, effect) = memory.compare(chain);
            let binding = memory
                .account(&self.user)
                .map_or(MasterKeyBinding::New, |account| account.binding(comparison, bound, ts));
            return (status(comparison, binding), effect);
        }
        let Some(scan) = &self.scan else {
            let mut memory = RootMemory::new(KnownChain::Keys(chain.to_vec()), Source::FirstSight);
            memory.set_account(&self.user, bound, ts, Source::FirstSight);
            return (
                status(ChainComparison::New, MasterKeyBinding::New),
                Some(Effect::Remember(memory)),
            );
        };
        // The first valid declaration after an unbound key identity was
        // verified in person: compared with the current key scanned.
        let Some(mut memory) = RootMemory::after_scan(scan, &self.user, chain, bound, ts) else {
            return (status(ChainComparison::Forked, MasterKeyBinding::New), None);
        };
        let (comparison, seen) = memory.compare(chain);
        let binding = memory
            .account(&self.user)
            .map_or(MasterKeyBinding::New, |account| account.binding(comparison, bound, ts));
        if let Some(Effect::Seen(longer)) = seen {
            memory.pending = Some(longer);
        }
        (status(comparison, binding), Some(Effect::Remember(memory)))
    }

    fn apply(&mut self, effect: Effect) {
        match (effect, &mut self.root) {
            (Effect::Remember(memory), root) => {
                *root = Some(memory);
                self.scan = None;
            }
            (Effect::Seen(chain), Some(memory)) => memory.pending = Some(chain),
            (Effect::Dispute, Some(memory)) => memory.disputed = true,
            (Effect::Seen(_) | Effect::Dispute, None) => {}
        }
    }

    /// The check of `fetched` with `declaration`, as it reads with what is
    /// remembered now.
    fn result(&self, fetched: &Fetched, declaration: DeclarationStatus) -> IdentityCheck {
        let kind = account_kind(&self.user);
        let key_identity = (kind == AccountKind::Key).then(|| {
            let accounts = match &self.root {
                None => KnownAccounts::None,
                Some(memory) => match memory.others_than(&self.user) {
                    accounts if !accounts.is_empty() => KnownAccounts::Others {
                        accounts,
                        rechecked: fetched.others_rechecked,
                    },
                    _ => KnownAccounts::This {
                        others: memory
                            .accounts
                            .iter()
                            .map(|account| account.user.clone())
                            .filter(|user| *user != self.user)
                            .collect(),
                    },
                },
            };
            KeyIdentityCheck {
                declaration,
                remembered: self.root.as_ref().map(RootMemory::accepted),
                accounts,
            }
        });
        let not_as_scanned = self.mismatch.as_ref().and_then(|scanned| scanned.fits(fetched)) == Some(false);
        let in_person = fetched.master_key.is_some() && self.in_person == fetched.master_key && !not_as_scanned;
        let signed = fetched.verified_by.is_some() && fetched.verified_by == self.signer;
        IdentityCheck {
            user_id: self.user.clone(),
            kind,
            master_key: fetched.master_key.clone(),
            verified: signed || in_person,
            verified_in_person: in_person,
            accepted: self.accepted.as_ref().map(|accepted| accepted.master_key.clone()),
            accepted_in_person: self.accepted_from().is_some_and(Source::is_in_person),
            not_as_scanned,
            key_identity,
        }
    }

    /// Where what a check compares with came from; `None` when there is
    /// nothing.
    fn accepted_from(&self) -> Option<Source> {
        if self.scan.is_some() {
            return Some(Source::InPerson);
        }
        match &self.root {
            Some(memory) => Some(
                memory
                    .account(&self.user)
                    .map_or(memory.chain_from, |account| account.from),
            ),
            None => self.accepted.as_ref().map(|accepted| accepted.from),
        }
    }

    /// `fetched` read against what is remembered now, changing nothing.
    fn reread(&self, fetched: &Fetched) -> IdentityCheck {
        let (declaration, _) = self.read(fetched);
        self.result(fetched, declaration)
    }

    /// The last check, as it reads now; `None` when there was none.
    pub(crate) fn last_check(&self) -> Option<IdentityCheck> {
        self.last.as_ref().map(|last| self.reread(&last.fetched))
    }

    /// Whether this is the account of a key identity whose declaration was
    /// accepted here, for this very account.
    pub(crate) fn is_remembered(&self) -> bool {
        self.root
            .as_ref()
            .is_some_and(|root| root.account(&self.user).is_some())
    }

    /// Whether the last check still found a declaration with another master
    /// key than the account uses, although the contact has had the time to
    /// publish a new one. Until then it may be making a new identity right
    /// now; from then on that is a warning like any other.
    pub(crate) fn is_overdue(&self) -> bool {
        let last = self.last.as_ref();
        last.and_then(|last| last.updating)
            .is_some_and(|updating| updating.is_overdue)
    }

    /// Keeps `check` of `fetched` as the last check. `ContactChanged` when
    /// it says something else than the one before.
    fn keep_check(
        &mut self,
        fetched: Fetched,
        updating: Option<Updating>,
        check: &IdentityCheck,
    ) -> Option<IdentityEvent> {
        let said = substance(check);
        let changed = self.last.as_ref().is_some_and(|last| last.said != said);
        self.last = Some(Checked {
            fetched,
            said,
            updating,
        });
        changed.then(|| IdentityEvent::ContactChanged(check.clone()))
    }

    /// A new check, from what was fetched just `now`.
    pub(crate) fn check(&mut self, fetched: Fetched, now: Timestamp) -> (IdentityCheck, Option<IdentityEvent>) {
        // A verification in person is of one master key.
        self.in_person
            .take_if(|verified| fetched.master_key.as_ref() != Some(verified));
        let (declaration, effect) = self.read(&fetched);
        if let Some(effect) = effect {
            self.apply(effect);
        }
        let mut check = self.result(&fetched, declaration.clone());
        if check.verdict() == IdentityVerdict::NoObjection
            && let Some(scanned) = self.mismatch.take_if(|scanned| scanned.fits(&fetched) == Some(true))
        {
            // What the user scanned is what the account shows now. From here
            // on that is what they accepted: only to forget the scan would
            // let a server show this once, and then go on as before.
            self.accept(&fetched, scanned.from);
            check = self.result(&fetched, declaration);
        }
        let updating = fetched.names_another_key().then(|| {
            let before = self.last.as_ref().and_then(|last| last.updating);
            // The clock may have been set back since.
            let since = before.map_or(now, |updating| updating.since.min(now));
            Updating {
                since,
                is_overdue: since.saturating_add(UPDATE_TIME) <= now,
            }
        });
        let event = self.keep_check(fetched, updating, &check);
        (check, event)
    }

    /// The account, one that [`Self::is_remembered`], has just said that its
    /// key was replaced: `chain` is the one of a valid declaration in its
    /// notice (`identity.md`, "更换通知"). What that says beyond what is
    /// remembered counts like an extension seen in the profile, so that no
    /// server can hide it any more, and the profile is to be looked at again.
    ///
    /// What the last check found is from before the replacement then, and says
    /// nothing against the contact: until the next one it reads as that of a
    /// contact who is making a new identity. A warning stays one.
    ///
    /// Without events nothing has changed: the notice says nothing new.
    pub(crate) fn hear(&mut self, chain: &[IdentityPublicKey], now: Timestamp) -> Vec<IdentityEvent> {
        let was_warning = self
            .last_check()
            .is_some_and(|check| check.verdict() == IdentityVerdict::Warning);
        let Some(root) = &mut self.root else {
            return Vec::new();
        };
        if !root.see(chain) {
            return Vec::new();
        }
        let is_disputed = root.disputed;
        let look_again = IdentityEvent::DevicesChanged {
            user_id: self.user.clone(),
        };
        let Some(Checked {
            mut fetched,
            mut updating,
            ..
        }) = self.last.clone()
        else {
            return vec![look_again];
        };
        if !was_warning && !is_disputed {
            fetched.declaration = Declared::of_another_key();
            updating = Some(Updating {
                since: now,
                is_overdue: false,
            });
        }
        let check = self.reread(&fetched);
        let changed = self.keep_check(fetched, updating, &check);
        changed.into_iter().chain([look_again]).collect()
    }

    /// The user confirms what the last check showed: `shown`.
    pub(crate) fn confirm(&mut self, shown: &ShownIdentity) -> Result<(IdentityCheck, IdentityEvent)> {
        let conflict = |code: &str, message: &str| UsirError::new(ErrorKind::Conflict, code, message);
        let last = self.last.as_ref().ok_or_else(|| {
            UsirError::new(
                ErrorKind::NotFound,
                client_codes::NOT_FOUND,
                "the contact was not checked",
            )
        })?;
        let fetched = last.fetched.clone();
        let check = self.reread(&fetched);
        let master_key = check
            .master_key
            .clone()
            .ok_or_else(|| conflict(codes::NOT_CONFIRMABLE, "the contact has no master key"))?;
        if check.shown().as_ref() != Some(shown) {
            return Err(conflict(
                codes::CHECK_CHANGED,
                "the last check found something else than what was shown",
            ));
        }
        match check.verdict() {
            IdentityVerdict::Warning => {
                return Err(conflict(
                    codes::NOT_CONFIRMABLE,
                    "a warning: only verifying in person ends it",
                ));
            }
            IdentityVerdict::Unbound => {
                return Err(conflict(
                    codes::NOT_CONFIRMABLE,
                    "nothing binds the master key: only verifying in person lets it through",
                ));
            }
            IdentityVerdict::Changed | IdentityVerdict::NoObjection => {}
        }
        self.accept(&fetched, Source::Confirmed);
        // To go on in spite of what they scanned is not to have verified it.
        self.in_person.take_if(|_| check.not_as_scanned);
        self.mismatch = None;
        Ok(self.confirmed(fetched, master_key, false))
    }

    /// The user scanned `scanned` on the contact's own phone. Right after
    /// [`Contact::check`] with what was fetched for it. What does not fit is
    /// remembered, and the event says so when it speaks against the contact.
    pub(crate) fn verify_in_person(
        &mut self,
        scanned: &ScannedIdentity,
    ) -> (Result<IdentityCheck>, Option<IdentityEvent>) {
        let Some(Checked { fetched, updating, .. }) = self.last.clone() else {
            return (Err(UsirError::internal("no check")), None);
        };
        let ScannedIdentity {
            master_key,
            current_key,
        } = scanned.clone();
        if let Some(why) = self.does_not_fit(scanned, &fetched) {
            self.mismatch = Some(Mismatch {
                master_key,
                key: current_key,
                from: Source::InPerson,
            });
            let check = self.reread(&fetched);
            let changed = self.keep_check(fetched, updating, &check);
            let mismatch = UsirError::new(ErrorKind::Conflict, codes::IN_PERSON_MISMATCH, why);
            return (Err(mismatch), changed);
        }
        self.accept(&fetched, Source::InPerson);
        match (fetched.valid(), &mut self.root, current_key) {
            (Some(_), Some(memory), _) => {
                memory.pending = None;
                memory.disputed = false;
            }
            // Nothing binds the master key and nothing is remembered: the
            // master key is verified, and the current key is kept for the
            // first declaration seen later.
            (None, _, Some(key)) => {
                let master_key = master_key.clone();
                self.scan = Some(Scan { key, master_key });
            }
            _ => {}
        }
        self.in_person = Some(master_key.clone());
        self.mismatch = None;
        let (check, confirmed) = self.confirmed(fetched, master_key, true);
        (Ok(check), Some(confirmed))
    }

    /// Why `scanned` is not what the account shows, if it is not.
    fn does_not_fit(&self, scanned: &ScannedIdentity, fetched: &Fetched) -> Option<&'static str> {
        if fetched.master_key.as_ref() != Some(&scanned.master_key) {
            return Some("the account uses another master key");
        }
        let current_key = scanned.current_key.as_ref()?;
        match (&fetched.declaration, fetched.valid()) {
            // Only the chain that ends with the key on the contact's phone:
            // whoever holds a retired key can sign another one.
            (_, Some((chain, _, _))) if chain.last() != Some(current_key) => {
                Some("the declaration ends with another key than the one scanned")
            }
            (_, Some(_)) => None,
            (Declared::Missing, None) if self.root.is_none() => None,
            (Declared::Missing, None) => Some("the declaration is missing although the root ID is known"),
            (_, None) => Some("the declaration fails"),
        }
    }

    /// The user accepts what the account shows: the valid declaration of a
    /// key identity, or the master key of any other account.
    fn accept(&mut self, fetched: &Fetched, from: Source) {
        if let Some((chain, bound, ts)) = fetched.valid() {
            let new = || RootMemory::new(KnownChain::Keys(chain.to_vec()), from);
            let mut memory = self.root.take().unwrap_or_else(new);
            memory.accept(chain, from);
            memory.set_account(&self.user, bound, ts, from);
            self.root = Some(memory);
            self.scan = None;
        } else if account_kind(&self.user) != AccountKind::Key
            && let Some(master_key) = &fetched.master_key
        {
            let known = self.accepted.take().filter(|known| known.master_key == *master_key);
            self.accepted = Some(Accepted {
                master_key: master_key.clone(),
                from: known.map_or(from, |known| known.from.and(from)),
            });
        }
    }

    /// The check of `fetched` as it reads after a confirmation, and the
    /// event that says so.
    fn confirmed(
        &mut self,
        fetched: Fetched,
        master_key: MasterKey,
        in_person: bool,
    ) -> (IdentityCheck, IdentityEvent) {
        let check = self.reread(&fetched);
        let declared = fetched.valid().map(|(chain, _, ts)| (chain_end(chain), ts));
        self.last = Some(Checked {
            fetched,
            said: substance(&check),
            updating: None,
        });
        let (chain_end, declaration_ts) = declared.unzip();
        let event = IdentityEvent::ContactConfirmed {
            user_id: self.user.clone(),
            master_key,
            chain_end,
            declaration_ts,
            in_person,
        };
        (check, event)
    }

    /// Adds what a peer record kept. `ContactChanged` when it replaced
    /// something and the last check reads differently now.
    pub(crate) fn remember_record(
        &mut self,
        record: &RecordedIdentity,
    ) -> Result<(RecordOutcome, Option<IdentityEvent>)> {
        if account_kind(&self.user) != AccountKind::Key {
            return Err(UsirError::invalid_input("not a key identity"));
        }
        if record.chain_end.length > MAX_ROTATIONS {
            return Err(UsirError::invalid_input("no chain is that long"));
        }
        if b64::decode_array::<32>(record.chain_end.key.as_str()).is_none() {
            return Err(UsirError::invalid_input("the chain end is not a key"));
        }
        let from = Source::Record {
            updated_ts: record.updated_ts,
        };
        let Some(memory) = &mut self.root else {
            let mut memory = RootMemory::new(KnownChain::End(record.chain_end.clone()), from);
            memory.set_account(&self.user, &record.master_key, record.declaration_ts, from);
            self.root = Some(memory);
            return Ok((RecordOutcome::Added, None));
        };
        let end = &record.chain_end;
        let chain = if memory.chain.agrees_with(end) && memory.chain.length() <= end.length {
            RecordOutcome::Agreed
        } else if memory.chain_from.yields_to_record(record.updated_ts) {
            memory.take_record(end, from);
            RecordOutcome::Replaced
        } else {
            RecordOutcome::Kept
        };
        let account = match memory.account(&self.user) {
            None => {
                memory.set_account(&self.user, &record.master_key, record.declaration_ts, from);
                RecordOutcome::Added
            }
            Some(known) if known.master_key == record.master_key => {
                let (ts, from) = (known.ts.max(record.declaration_ts), known.from);
                memory.set_account(&self.user, &record.master_key, ts, from);
                RecordOutcome::Agreed
            }
            Some(known) if known.from.yields_to_record(record.updated_ts) => {
                memory.set_account(&self.user, &record.master_key, record.declaration_ts, from);
                RecordOutcome::Replaced
            }
            Some(_) => RecordOutcome::Kept,
        };
        let outcome = [RecordOutcome::Replaced, RecordOutcome::Kept, RecordOutcome::Added]
            .into_iter()
            .find(|outcome| *outcome == chain || *outcome == account)
            .unwrap_or(RecordOutcome::Agreed);
        let event = match (&self.last, outcome) {
            (Some(last), RecordOutcome::Replaced) => {
                let (fetched, updating) = (last.fetched.clone(), last.updating);
                let check = self.reread(&fetched);
                self.keep_check(fetched, updating, &check)
            }
            _ => None,
        };
        Ok((outcome, event))
    }
}

/// What a check says, to tell whether a later one says something else:
/// another kind, master key, declaration, verdict, remembered chain or known
/// accounts, or that it does not fit what was scanned. A second look at the
/// same valid declaration (`New`, then `Same`) and the verified flags do not
/// count. Kept in the archive, so it names everything itself.
fn substance(check: &IdentityCheck) -> String {
    let verdict = match check.verdict() {
        IdentityVerdict::NoObjection => "no_objection",
        IdentityVerdict::Unbound => "unbound",
        IdentityVerdict::Changed => "changed",
        IdentityVerdict::Warning => "warning",
    };
    let end = |end: &ChainEnd| json!([end.length, end.key]);
    let key_identity = check.key_identity.as_ref().map(|k| {
        let declaration = match &k.declaration {
            DeclarationStatus::Missing => json!("missing"),
            DeclarationStatus::Invalid { reason } => json!({ "invalid": reason }),
            DeclarationStatus::Valid { presented, ts, .. } => json!({ "valid": end(presented), "ts": ts }),
        };
        let accounts = match &k.accounts {
            KnownAccounts::None => json!(null),
            KnownAccounts::This { others } => json!({ "this": others }),
            KnownAccounts::Others { accounts, rechecked } => json!({ "others": accounts, "rechecked": rechecked }),
        };
        json!([declaration, k.remembered.as_ref().map(end), accounts])
    });
    let mut says = vec![json!(check.kind), json!(check.master_key), json!(verdict)];
    says.push(json!(key_identity));
    says.extend(check.not_as_scanned.then(|| json!("not_as_scanned")));
    json!(says).to_string()
}

#[cfg(test)]
mod tests;
