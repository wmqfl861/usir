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

use serde::{Deserialize, Serialize};
use serde_json::json;
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    AccountKind, ChainComparison, ChainEnd, DeclarationStatus, IdentityCheck, IdentityEvent, IdentityPublicKey,
    IdentityVerdict, KeyIdentityCheck, KnownAccounts, MAX_ROTATIONS, MasterKeyBinding, RecordOutcome, RecordedIdentity,
    ScannedIdentity, ShownIdentity, codes,
};
use usir_types::{ErrorKind, MasterKey, Result, UserId, UsirError};

use crate::{account_id, b64};

/// The most accounts remembered for one root ID; the oldest goes first.
const MAX_ACCOUNTS: usize = 8;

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
    /// The user verified it in person on this device.
    InPerson,
}

impl Source {
    /// Whether a peer record written at `updated_ts` that disagrees replaces
    /// what came from here.
    fn yields_to_record(self, updated_ts: i64) -> bool {
        match self {
            Self::FirstSight => true,
            Self::Record { updated_ts: earlier } => updated_ts > earlier,
            Self::Confirmed | Self::InPerson => false,
        }
    }

    /// What came from here is accepted once more, `from` there: confirming
    /// takes nothing from what was verified in person.
    fn accepted_again(self, from: Self) -> Self {
        if self == Self::InPerson { self } else { from }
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

    /// The accounts the root ID is known from when `user` is none of them.
    pub(crate) fn others_than(&self, user: &UserId) -> Vec<UserId> {
        match self.account(user) {
            Some(_) => Vec::new(),
            None => self.accounts.iter().map(|account| account.user.clone()).collect(),
        }
    }

    fn set_account(&mut self, user: &UserId, master_key: &MasterKey, ts: i64, from: Source) {
        let known = self.account(user).filter(|account| account.master_key == *master_key);
        let from = known.map_or(from, |account| account.from.accepted_again(from));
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
            self.chain_from.accepted_again(from)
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

/// The master key that the user accepted last for an account that is no key
/// identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Accepted {
    master_key: MasterKey,
    /// Confirmed or verified in person.
    from: Source,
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
}

/// The last check of an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checked {
    fetched: Fetched,
    /// What the check said then ([`substance`]), to tell a change.
    said: String,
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
        let Some(position) = chain.iter().position(|key| *key == scan.key) else {
            return (status(ChainComparison::Forked, MasterKeyBinding::New), None);
        };
        let mut memory = RootMemory::new(KnownChain::Keys(chain[..=position].to_vec()), Source::InPerson);
        let accepted_ts = if position + 1 == chain.len() && *bound == scan.master_key {
            ts
        } else {
            0
        };
        memory.set_account(&self.user, &scan.master_key, accepted_ts, Source::InPerson);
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
        let in_person = fetched.master_key.is_some() && self.in_person == fetched.master_key;
        let signed = fetched.verified_by.is_some() && fetched.verified_by == self.signer;
        IdentityCheck {
            user_id: self.user.clone(),
            kind,
            master_key: fetched.master_key.clone(),
            verified: signed || in_person,
            verified_in_person: in_person,
            accepted: self.accepted.as_ref().map(|accepted| accepted.master_key.clone()),
            accepted_in_person: self.accepted_from() == Some(Source::InPerson),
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

    /// Keeps `check` of `fetched` as the last check. `ContactChanged` when
    /// it says something else than the one before.
    fn keep_check(&mut self, fetched: Fetched, check: &IdentityCheck) -> Option<IdentityEvent> {
        let said = substance(check);
        let changed = self.last.as_ref().is_some_and(|last| last.said != said);
        self.last = Some(Checked { fetched, said });
        changed.then(|| IdentityEvent::ContactChanged(check.clone()))
    }

    /// A new check, from what was just fetched.
    pub(crate) fn check(&mut self, fetched: Fetched) -> (IdentityCheck, Option<IdentityEvent>) {
        // A verification in person is of one master key.
        self.in_person
            .take_if(|verified| fetched.master_key.as_ref() != Some(verified));
        let (declaration, effect) = self.read(&fetched);
        if let Some(effect) = effect {
            self.apply(effect);
        }
        let check = self.result(&fetched, declaration);
        let event = self.keep_check(fetched, &check);
        (check, event)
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
        if let Some((chain, bound, ts)) = fetched.valid() {
            let mut memory = self
                .root
                .take()
                .unwrap_or_else(|| RootMemory::new(KnownChain::Keys(chain.to_vec()), Source::Confirmed));
            memory.accept(chain, Source::Confirmed);
            memory.set_account(&self.user, bound, ts, Source::Confirmed);
            self.root = Some(memory);
            self.scan = None;
        }
        self.accept(&master_key, Source::Confirmed);
        Ok(self.confirmed(fetched, master_key, false))
    }

    /// The user scanned `scanned` on the contact's own phone. Right after
    /// [`Contact::check`] with what was fetched for it.
    pub(crate) fn verify_in_person(&mut self, scanned: &ScannedIdentity) -> Result<(IdentityCheck, IdentityEvent)> {
        let mismatch = |message: &str| UsirError::new(ErrorKind::Conflict, codes::IN_PERSON_MISMATCH, message);
        let last = self.last.as_ref().ok_or_else(|| UsirError::internal("no check"))?;
        let fetched = last.fetched.clone();
        let master_key = &scanned.master_key;
        if fetched.master_key.as_ref() != Some(master_key) {
            return Err(mismatch("the account uses another master key"));
        }
        if let Some(current_key) = &scanned.current_key {
            match (&fetched.declaration, fetched.valid()) {
                (_, Some((chain, _, ts))) => {
                    // Only the chain that ends with the key on the contact's
                    // phone: whoever holds a retired key can sign another
                    // one.
                    if chain.last() != Some(current_key) {
                        return Err(mismatch("the declaration ends with another key than the one scanned"));
                    }
                    let mut memory = self
                        .root
                        .take()
                        .unwrap_or_else(|| RootMemory::new(KnownChain::Keys(chain.to_vec()), Source::InPerson));
                    memory.accept(chain, Source::InPerson);
                    memory.pending = None;
                    memory.disputed = false;
                    memory.set_account(&self.user, master_key, ts, Source::InPerson);
                    self.root = Some(memory);
                    self.scan = None;
                }
                // Nothing binds the master key and nothing is remembered:
                // the master key is verified, and the current key is kept
                // for the first declaration seen later.
                (Declared::Missing, _) if self.root.is_none() => {
                    self.scan = Some(Scan {
                        key: current_key.clone(),
                        master_key: master_key.clone(),
                    });
                }
                (Declared::Missing, _) => {
                    return Err(mismatch("the declaration is missing although the root ID is known"));
                }
                _ => return Err(mismatch("the declaration fails")),
            }
        }
        self.in_person = Some(master_key.clone());
        self.accept(master_key, Source::InPerson);
        Ok(self.confirmed(fetched, master_key.clone(), true))
    }

    /// The user accepts `master_key` for an account that is no key identity:
    /// for one, what is remembered for its root ID says so.
    fn accept(&mut self, master_key: &MasterKey, from: Source) {
        if account_kind(&self.user) != AccountKind::Key {
            let known = self.accepted.take().filter(|known| known.master_key == *master_key);
            self.accepted = Some(Accepted {
                master_key: master_key.clone(),
                from: known.map_or(from, |known| known.from.accepted_again(from)),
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
                let fetched = last.fetched.clone();
                let check = self.reread(&fetched);
                self.keep_check(fetched, &check)
            }
            _ => None,
        };
        Ok((outcome, event))
    }
}

/// What a check says, to tell whether a later one says something else:
/// another kind, master key, declaration, verdict, remembered chain or known
/// accounts. A second look at the same valid declaration (`New`, then
/// `Same`) and the verified flags do not count. Kept in the archive, so it
/// names everything itself.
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
    json!([check.kind, check.master_key, verdict, key_identity]).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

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
            pending: Some(vec![first, second, third]),
            disputed: true,
            accounts: vec![
                account("a", Source::Record { updated_ts: 2 }),
                account("b", Source::InPerson),
            ],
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
        ] {
            assert_eq!(serde_json::to_string(&memory).unwrap(), text);
            assert_eq!(serde_json::from_str::<RootMemory>(text).unwrap(), memory);
        }
    }
}
