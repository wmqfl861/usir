// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of the account of a user over the years: they set what brings
//! its keys back, start over, move to other phones in every way there is, use
//! another app that starts a key backup, and write messages, in any order; and
//! at any moment the connection breaks, the phone cannot write something down,
//! or the app is closed.
//!
//! The other tests break one step at each of its places. Here the steps come
//! one after the other, broken or not, as nobody would think of them. Whatever
//! came before:
//!
//! - What the phone says brings the account back does so, with every message.
//! - What has recovered an earlier identity opens nothing of a later one, and
//!   no phone that knows of it lets the user take it again.
//! - The user can always go on: what they set or start works once nothing
//!   breaks any more.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::pin::pin;
use std::task::Poll;

use futures::poll;
use usir_types::crypto::RecoveryOutcome;

use super::moving::{backup_of, front_of, take};
use super::recovering::{Message, Real, alices_phone, brings_back, brings_back_the_keys, known, typed};
use super::resetting::{opened_again, reused};
use super::setting_up::{DAY, reads_message, write_message};
use super::verification::TIME_TO_HAND_OVER;
use super::verifying::Phones;
use super::*;
use crate::backup::origin::Origin;
use crate::record_key::encode_master_key;

/// What goes wrong while a phone does something.
#[derive(Clone, Copy, Debug)]
pub(super) enum Breaks {
    Nothing,
    /// The connection does at the request that comes after `answered` others.
    /// The server has `heard` of it or not.
    Connection {
        answered: usize,
        heard: bool,
    },
    /// The connection does halfway through a call that takes several requests:
    /// the server has done what `changes` of them asked for.
    Halfway {
        changes: usize,
    },
    /// The phone cannot write something down after `written` others, and it
    /// `is_there` all the same or not.
    Storage {
        written: usize,
        is_there: bool,
    },
    /// The app is closed after so many turns.
    App {
        turns: usize,
    },
}

/// How something ended that a phone did.
#[derive(Debug)]
pub(super) enum Ended<T> {
    Done(T),
    Failed(UsirError),
    /// The app was closed meanwhile.
    Closed,
}

/// Where it goes wrong for the phones of `user`.
pub(super) struct Around<'a> {
    pub(super) network: &'a Network,
    pub(super) server: &'a FakeMatrix,
    pub(super) user: UserId,
}

impl Around<'_> {
    fn break_after_writes(&self, changes: Option<usize>) -> bool {
        self.server
            .break_after_writes(&self.user, changes)
            .expect("the account")
    }
}

impl Breaks {
    /// Does `work` while this goes wrong. Answers whether it did.
    pub(super) async fn during<T>(
        self,
        around: &Around<'_>,
        work: impl Future<Output = Result<T>>,
    ) -> (Ended<T>, bool) {
        let network = around.network;
        let mut work = pin!(work);
        match self {
            Self::Nothing => {}
            Self::Connection { answered, heard } => network.break_after(answered, heard),
            Self::Halfway { changes } => drop(around.break_after_writes(Some(changes))),
            Self::Storage { written, is_there } => network.fail_to_write_after(written, is_there),
            Self::App { turns } => {
                for _ in 0..turns {
                    if let Poll::Ready(ended) = poll!(&mut work) {
                        return (ended.map_or_else(Ended::Failed, Ended::Done), false);
                    }
                }
                return (Ended::Closed, true);
            }
        }
        let ended = work.await;
        let is_whole = around.break_after_writes(None);
        let has_broken = network.mend() && !is_whole && !matches!(self, Self::Nothing);
        (ended.map_or_else(Ended::Failed, Ended::Done), has_broken)
    }
}

/// What happens in a walk is left to chance, the same for the same seed.
pub(super) struct Story {
    rng: SeededRng,
    /// All of it, for whoever reads that a test failed.
    pub(super) what: String,
    /// How often which kinds of things have happened.
    pub(super) did: BTreeMap<&'static str, usize>,
}

impl Story {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            rng: SeededRng::new(seed),
            what: format!("seed {seed}"),
            did: BTreeMap::new(),
        }
    }

    pub(super) fn below(&self, n: usize) -> usize {
        (self.rng.next_u64() % n as u64) as usize
    }

    pub(super) fn one_in(&self, n: usize) -> bool {
        self.below(n) == 0
    }

    /// What goes wrong next, with something that takes so many `requests`:
    /// nothing in every other step.
    pub(super) fn breaks(&self, requests: usize) -> Breaks {
        match self.below(8) {
            0 => Breaks::Connection {
                answered: self.below(requests),
                heard: self.one_in(2),
            },
            1 => Breaks::Halfway {
                changes: self.below(requests),
            },
            2 => Breaks::Storage {
                written: self.below(requests / 2),
                is_there: self.one_in(2),
            },
            3 => Breaks::App {
                turns: self.below(requests * 4),
            },
            _ => Breaks::Nothing,
        }
    }

    pub(super) fn note(&mut self, step: impl std::fmt::Display) {
        self.what = format!("{}\n  {step}", self.what);
    }

    pub(super) fn counts(&mut self, what: &'static str) {
        *self.did.entry(what).or_default() += 1;
    }
}

/// How many walks there are, and of how many steps. `WALK_FROM`, `WALKS` and
/// `STEPS` take them further than every run does.
pub(super) fn how_far(walks: u64, steps: u64) -> (Range<u64>, u64) {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(or);
    let from = number("WALK_FROM", 0);
    (from..from + number("WALKS", walks), number("STEPS", steps))
}

/// The walks of `seeds` look at nothing unless each of the `kinds` of things
/// has happened in one of them. One alone, which somebody takes once more to
/// see what becomes of it, need not have all of them.
pub(super) fn all_happened(kinds: &[&str], did: &BTreeMap<&str, usize>, seeds: &Range<u64>) {
    for kind in kinds {
        let is_there = did.contains_key(kind) || seeds.end - seeds.start == 1;
        assert!(is_there, "{kind}: never happened");
    }
}

/// A recovery key or a password that the user has.
struct Secret {
    text: String,
    /// The identities that it has recovered, by their numbers.
    used: BTreeSet<usize>,
    /// Those that it may have: setting it broke off.
    maybe: BTreeSet<usize>,
    /// The user has typed it on the phone that they have now, and it brought
    /// nothing back.
    was_typed: bool,
}

/// A backup that the user has made.
struct Backup {
    body: Vec<u8>,
    messages: Vec<Message>,
}

/// The user and what they have.
struct Walk<'a> {
    setup: &'a Setup<'a, RealIdentityHarness>,
    story: Story,
    /// The phone that has the account.
    phone: Real<'a>,
    phones: u64,
    secrets: Vec<Secret>,
    /// Which one brings the account back, once setting it has worked.
    is_set: Option<usize>,
    /// The phone knows of everything in [`Secret::used`].
    knows_all: bool,
    /// The master key of every identity that the account had. The last one is
    /// what the server shows now.
    identities: Vec<MasterKey>,
    /// What the phone can read.
    messages: Vec<Message>,
    /// How many of them had reached the key backup before another app started
    /// one whose key it keeps to itself, if that is the present one.
    backed_up: Option<usize>,
    backups: Vec<Backup>,
}

impl<'a> Walk<'a> {
    async fn new(setup: &'a Setup<'a, RealIdentityHarness>, seed: u64) -> Self {
        let phone = alices_phone(setup, seed * 100).await;
        let mut walk = Self {
            setup,
            story: Story::new(seed),
            phone,
            phones: seed * 100,
            secrets: Vec::new(),
            is_set: None,
            knows_all: true,
            identities: Vec::new(),
            messages: Vec::new(),
            backed_up: None,
            backups: Vec::new(),
        };
        walk.look();
        walk
    }

    fn around(&self) -> Around<'a> {
        Around {
            network: &self.setup.harness.network,
            server: &self.setup.server,
            user: self.phone.user_id(),
        }
    }

    /// What goes wrong next.
    fn breaks(&self) -> Breaks {
        self.story.breaks(16)
    }

    /// Notes which identity the server shows now, and gives its number.
    fn look(&mut self) -> usize {
        let shown = self.setup.server.shown_identity(&self.phone.user_id());
        let shown = self.setup.harness.network.master_key(&shown.expect("an identity"));
        if self.identities.last() != Some(&shown) {
            assert!(!self.identities.contains(&shown), "{}", self.story.what);
            self.identities.push(shown);
        }
        self.identities.len() - 1
    }

    /// Something new for the user to recover the account with.
    fn new_secret(&mut self) -> usize {
        let text = if self.story.one_in(2) {
            self.phone.client.generate_recovery_key().unwrap().expose().to_owned()
        } else {
            format!("password number {} of Alice", self.secrets.len())
        };
        self.secrets.push(Secret {
            text,
            used: BTreeSet::new(),
            maybe: BTreeSet::new(),
            was_typed: false,
        });
        self.secrets.len() - 1
    }

    /// Something new, or what the user has had before.
    fn some_secret(&mut self) -> usize {
        match self.secrets.len() {
            0 => self.new_secret(),
            _ if self.story.one_in(3) => self.new_secret(),
            n => self.story.below(n),
        }
    }

    /// Which of the secrets opens the account's default key.
    async fn opens(&self) -> Option<usize> {
        let client = &self.phone.client;
        let default = client.default_recovery_key().await.unwrap()?;
        for (n, secret) in self.secrets.iter().enumerate() {
            if client.opens(&typed(&secret.text, &self.phone), &default).await.unwrap() {
                return Some(n);
            }
        }
        None
    }

    /// Whether the phone may refuse the secret `n` for the identity `now`, and
    /// whether it has to. A `reset` wants one that is new.
    fn refusal(&self, n: usize, now: usize, is_reset: bool) -> (bool, bool) {
        let secret = &self.secrets[n];
        let others = |of: &BTreeSet<usize>| of.iter().any(|identity| is_reset || *identity != now);
        let is_its_own = !is_reset && self.knows_all && secret.used.contains(&now);
        let may = others(&secret.used) || others(&secret.maybe);
        let is_doubtful = secret.was_typed || !self.knows_all && !(secret.used.is_empty() && secret.maybe.is_empty());
        (
            may || is_doubtful && !is_its_own,
            self.knows_all && others(&secret.used),
        )
    }

    /// Whether a reset on the phone has not come to its end, as far as that
    /// knows.
    async fn is_resetting(&self) -> bool {
        self.phone
            .identity
            .archive
            .record(MODULE, "reset")
            .await
            .unwrap()
            .is_some()
    }

    async fn holds(&self) -> bool {
        self.phone.client.held_master_key().await.unwrap().is_some()
    }

    /// What `ended` like that while something broke or not: `true` when it was
    /// done, `false` when it may have been done by half. Refused only when it
    /// may be.
    fn is_done<T: std::fmt::Debug>(&self, ended: &Ended<T>, has_broken: bool, may: bool, has_to: bool) -> Option<bool> {
        let what = &self.story.what;
        match ended {
            Ended::Done(_) => {
                assert!(!has_to, "{what}: it is not refused");
                Some(true)
            }
            Ended::Failed(error) if code(error.clone()) == reused() => {
                assert!(may, "{what}: it is refused");
                None
            }
            Ended::Failed(error) => {
                assert!(has_broken, "{what}: {error:?}");
                Some(false)
            }
            Ended::Closed => Some(false),
        }
    }

    /// The user sets the secret `n`.
    async fn sets(&mut self, n: usize, breaks: Breaks) {
        self.story
            .note(format!("sets {n}: {:?}, {breaks:?}", self.secrets[n].text));
        let now = self.look();
        let (may, has_to) = self.refusal(n, now, false);
        let around = self.around();
        let set = self.phone.identity.set_recovery(&self.secrets[n].text);
        let (ended, has_broken) = breaks.during(&around, set).await;
        self.story.note(format!("  {ended:?}"));
        self.took(n, self.is_done(&ended, has_broken, may, has_to));
    }

    /// The user starts over with the secret `n`.
    async fn starts_over(&mut self, n: usize, breaks: [Breaks; 2]) {
        self.story
            .note(format!("starts over with {n}: {:?}, {breaks:?}", self.secrets[n].text));
        let now = self.look();
        // It goes on with one that has not come to its end, or begins one.
        let ways = match self.is_resetting().await {
            true => vec![self.refusal(n, now, false), self.refusal(n, now, true)],
            false => vec![self.refusal(n, now, true)],
        };
        let may = ways.iter().any(|(may, _)| *may);
        let has_to = ways.iter().all(|(_, has_to)| *has_to);
        let around = self.around();
        let [first, then] = breaks;
        let identity = &self.phone.identity;
        let (started, has_broken) = first
            .during(&around, identity.start_reset(Some(&self.secrets[n].text)))
            .await;
        self.story.note(format!("  {started:?}"));
        let mut is_done = self.is_done(&started, has_broken, may, has_to);
        if let Ended::Done(ResetStarted::NeedsReauth(pending)) = &started {
            let user = self.phone.user_id();
            let credential = self
                .setup
                .server
                .reauth_credential(&user, &pending.uia_session)
                .unwrap();
            let finish = self.phone.identity.finish_reset(pending, &credential);
            let (ended, has_broken) = then.during(&around, finish).await;
            self.story.note(format!("  {ended:?}"));
            is_done = self.is_done(&ended, has_broken, false, false);
        }
        self.took(n, is_done);
    }

    /// Notes what became of setting the secret `n`, or of starting over with
    /// it ([`Self::is_done`]).
    fn took(&mut self, n: usize, is_done: Option<bool>) {
        let now = self.look();
        let secret = &mut self.secrets[n];
        match is_done {
            Some(true) => {
                secret.used.insert(now);
                self.is_set = Some(n);
                self.backed_up = None;
                self.story.counts("done");
            }
            Some(false) => {
                secret.maybe.insert(now);
                self.is_set = None;
                self.story.counts("broke off");
            }
            None => self.story.counts("refused"),
        }
    }

    /// What may come after a step that broke off, or any other.
    async fn goes_on(&mut self) {
        sync(self.setup.harness, &self.phone).await;
        match self.story.below(3) {
            0 => {}
            1 => {
                self.story.note("the app makes its modules anew");
                self.phone.identity = restarted(&self.phone.identity);
            }
            _ => {
                self.story.note("the app is opened again");
                self.phone = opened_again(self.setup, &self.phone).await;
            }
        }
    }

    /// What the app does at every start and once a day.
    async fn runs(&mut self, breaks: Breaks) {
        self.story.note(format!("a day later, {breaks:?}"));
        self.setup.harness.clock.advance(DAY);
        let around = self.around();
        let identity = &self.phone.identity;
        let run = async {
            let set_up = identity.set_up().await;
            identity.look_at_recovery().await?;
            set_up
        };
        let (ended, has_broken) = breaks.during(&around, run).await;
        self.story.note(format!("  {ended:?}"));
        self.is_done(&ended, has_broken, false, false);
    }

    /// The user logs in on another phone.
    async fn logs_in(&mut self) -> Real<'a> {
        self.phones += 1;
        let user = self.phone.user_id();
        let client = self.setup.server.logged_in_client(user.localpart().unwrap()).await;
        let new = self.setup.phone_of(client, self.phones);
        new.client.sync_once(Duration::ZERO).await.unwrap();
        if self.story.one_in(2) {
            assert_eq!(new.identity.set_up().await.expect(&self.story.what), SetUp::NotHeld);
        }
        new
    }

    /// The account is on `new` from now on, and the old phone is logged out.
    /// `is_whole` says that `new` has to have everything that the old one had
    /// put on the server.
    async fn moves_to(&mut self, new: Real<'a>, typed_there: &[usize], is_whole: bool) {
        let old = std::mem::replace(&mut self.phone, new);
        old.client.log_out().await.unwrap();
        self.story.counts(match self.is_set {
            Some(_) => "moved",
            None => "moved with nothing that recovers the account for sure",
        });
        for (n, secret) in self.secrets.iter_mut().enumerate() {
            secret.was_typed = typed_there.contains(&n);
        }
        self.knows_all &= is_whole;
        let messages = std::mem::take(&mut self.messages);
        let mut backed_up = self.backed_up.unwrap_or(messages.len());
        for (n, message) in messages.into_iter().enumerate() {
            let was_there = self.backed_up.is_none_or(|there| n < there);
            if reads_message(&self.phone, &message).await {
                self.messages.push(message);
            } else {
                assert!(!(is_whole && was_there), "{}: {message:?} is lost", self.story.what);
                backed_up -= usize::from(was_there);
            }
        }
        self.backed_up = self.backed_up.map(|_| backed_up);
    }

    /// The user takes another phone and types what they have.
    async fn types_on_another_phone(&mut self) {
        self.story.note("takes another phone and types there");
        let new = self.logs_in().await;
        let now = self.look();
        let mut in_vain = Vec::new();
        let mut order: Vec<usize> = (0..self.secrets.len()).collect();
        let first = self.story.below(order.len().max(1));
        order.rotate_left(first);
        for n in order {
            let secret = &self.secrets[n];
            let mut breaks = self.breaks();
            loop {
                let around = self.around();
                let restore = async {
                    let outcome = new.identity.restore_keys(Some(&secret.text)).await?;
                    let room_keys = new.identity.restore_room_keys().await?;
                    Ok((outcome, room_keys))
                };
                let (ended, has_broken) = breaks.during(&around, restore).await;
                let typed = format!("\n    types {n}, {breaks:?}: {ended:?}");
                self.story.what.push_str(&typed);
                match ended {
                    Ended::Done((outcome, _)) => {
                        assert!(
                            secret.used.contains(&now) || secret.maybe.contains(&now),
                            "{}: it opens an identity that it never recovered",
                            self.story.what
                        );
                        let is_whole = self.is_set == Some(n);
                        assert!(outcome == RecoveryOutcome::Complete || !is_whole, "{}", self.story.what);
                        let set_up = new.identity.set_up().await;
                        assert_eq!(set_up.expect(&self.story.what), SetUp::Ready, "{}", self.story.what);
                        self.moves_to(new, &in_vain, is_whole).await;
                        self.took(n, Some(true));
                        return;
                    }
                    Ended::Failed(error) if !has_broken => {
                        assert_ne!(self.is_set, Some(n), "{}: {error:?}", self.story.what);
                        in_vain.push(n);
                        break;
                    }
                    Ended::Failed(_) | Ended::Closed => {
                        // While the phone lacks the identity it asks for that
                        // once more, and for nothing when it has it.
                        let set_up = new.identity.set_up().await.expect(&self.story.what);
                        if set_up == SetUp::Ready && self.story.one_in(2) {
                            self.story.note("  and does not type it again");
                            self.story.counts("typed once, although it broke off");
                            let is_whole = self.is_set == Some(n) && self.backed_up.is_none();
                            self.moves_to(new, &in_vain, is_whole).await;
                            self.took(n, Some(is_whole));
                            return;
                        }
                        breaks = Breaks::Nothing;
                    }
                }
            }
        }
        // Nothing helps. They go back to the old one, if they still have it.
        self.story.counts("nothing helps");
        if self.story.one_in(2) {
            self.story.note("  goes back to the old one");
            new.client.log_out().await.unwrap();
            return;
        }
        self.moves_to(new, &in_vain, false).await;
        self.is_set = None;
        let n = self.new_secret();
        self.starts_over(n, [Breaks::Nothing; 2]).await;
    }

    /// The user takes another phone, and the old one verifies it.
    async fn shows_the_old_phone(&mut self) {
        self.story.note("takes another phone and compares it with the old one");
        let new = self.logs_in().await;
        let phones = Phones::new(self.setup.harness, &self.phone, &new);
        let (mut on_new, mut on_old) = phones.compare().await;
        phones.confirm(&mut on_new, &mut on_old).await;
        if !on_new.is_done() {
            // The old phone has no record key to give.
            self.setup.harness.clock.advance(TIME_TO_HAND_OVER);
            phones.go_on(&mut on_new, &mut on_old).await;
        }
        assert!(on_new.is_done() && on_old.is_done(), "{}", self.story.what);
        assert!(phones.keys_are_there().await, "{}", self.story.what);
        let set_up = new.identity.set_up().await;
        assert_eq!(set_up.expect(&self.story.what), SetUp::Ready, "{}", self.story.what);
        // What the old one hands over opens the present key backup and no other.
        let is_whole = self.is_set.is_some() && self.backed_up.is_none();
        self.moves_to(new, &[], is_whole).await;
    }

    /// Another app of the user starts a key backup, and nobody else has its key.
    /// The phone says that something is missing: what it writes from now on is
    /// in none.
    fn uses_another_app(&mut self) {
        self.story.note("another app starts a key backup");
        self.setup.server.add_key_backup(&self.phone.user_id()).unwrap();
        self.backed_up.get_or_insert(self.messages.len());
        self.story.counts("a key backup of another app");
    }

    async fn makes_a_backup(&mut self) {
        self.story.note("makes a backup");
        let body = backup_of(&self.phone).await;
        let messages = self.messages.clone();
        self.backups.push(Backup { body, messages });
    }

    /// The phone takes the backup `n`, when it is of the identity that the
    /// account has now.
    async fn takes_the_backup(&mut self, phone: &Real<'_>, n: usize) -> bool {
        let backup = &self.backups[n];
        let identity = Arc::new(restarted(&phone.identity));
        let origin = identity
            .backup_origin(&front_of(&backup.body))
            .await
            .expect(&self.story.what);
        if origin != Origin::Own {
            assert_eq!(origin, Origin::Unknown, "{}", self.story.what);
            return false;
        }
        let imported = take(&identity, &backup.body, origin).await.expect(&self.story.what);
        assert!(!imported.damaged && !imported.needs_update, "{}", self.story.what);
        for message in &backup.messages {
            assert!(reads_message(phone, message).await, "{}: {message:?}", self.story.what);
        }
        true
    }

    /// The user takes another phone, with a backup from the old one.
    async fn takes_a_backup_along(&mut self) {
        self.makes_a_backup().await;
        self.story.note("takes another phone and imports it there");
        let new = self.logs_in().await;
        let is_taken = self.takes_the_backup(&new, self.backups.len() - 1).await;
        assert!(is_taken, "{}: it is their own", self.story.what);
        let set_up = new.identity.set_up().await;
        assert_eq!(set_up.expect(&self.story.what), SetUp::Ready, "{}", self.story.what);
        self.moves_to(new, &[], true).await;
    }

    async fn imports_an_old_backup(&mut self) {
        let n = self.story.below(self.backups.len());
        self.story.note(format!("imports the backup {n}"));
        let phone = std::mem::replace(&mut self.phone, self.setup.phone(0));
        let is_taken = self.takes_the_backup(&phone, n).await;
        self.phone = phone;
        self.story.note(format!("  {is_taken}"));
        self.story
            .counts(if is_taken { "imported" } else { "of an earlier identity" });
        if is_taken {
            for message in self.backups[n].messages.clone() {
                if !self.messages.contains(&message) {
                    self.messages.push(message);
                }
            }
        }
    }

    async fn step(&mut self) {
        if !self.holds().await {
            // The server has a new identity whose keys the app lost when it
            // was closed. The user can only begin once more.
            let set_up = self.phone.identity.set_up().await.expect(&self.story.what);
            if set_up == SetUp::NotHeld {
                let n = self.new_secret();
                self.starts_over(n, [self.breaks(), self.breaks()]).await;
                return self.goes_on().await;
            }
        }
        match self.story.below(13) {
            0 | 1 => {
                self.story.note("writes a message");
                let message = write_message(&self.phone).await;
                self.messages.push(message);
            }
            2..=4 => {
                let n = self.some_secret();
                self.sets(n, self.breaks()).await;
            }
            5 | 6 => {
                let n = self.some_secret();
                self.starts_over(n, [self.breaks(), self.breaks()]).await;
            }
            7 => self.runs(self.breaks()).await,
            8 => self.types_on_another_phone().await,
            9 => self.shows_the_old_phone().await,
            10 => self.takes_a_backup_along().await,
            11 => self.uses_another_app(),
            _ if self.backups.is_empty() => self.makes_a_backup().await,
            _ => self.imports_an_old_backup().await,
        }
        self.goes_on().await;
    }

    /// Whatever came before: the phone has everything, and what it says about
    /// the secrets of the user is so.
    async fn is_right(&mut self) {
        self.story.note("is it right?");
        let what = self.story.what.clone();
        let now = self.look();
        let phone = &self.phone;
        let set_up = phone.identity.set_up().await.expect(&what);
        phone.identity.look_at_recovery().await.expect(&what);
        for message in &self.messages {
            assert!(reads_message(phone, message).await, "{what}: {message:?} is lost");
        }
        if set_up == SetUp::NotHeld {
            assert!(!self.holds().await && self.is_set.is_none(), "{what}");
            return;
        }
        let held = phone.identity.crypto.held_master_key().await.unwrap();
        assert_eq!(held.as_ref(), Some(&self.identities[now]), "{what}");
        let has = known(phone).await.expect(&what).has;
        if has == Recovery::Missing {
            assert!(self.is_set.is_none() || self.backed_up.is_some(), "{what}: it works");
            self.story.counts("missing");
            return;
        }
        let opens = self.opens().await.expect(&what);
        assert!(self.is_set.is_none_or(|set| set == opens), "{what}: {opens} opens it");
        let is_key = !self.secrets[opens].text.starts_with("password");
        assert_eq!(has == Recovery::Key, is_key, "{what}");
        let messages: Vec<&Message> = self.messages.iter().collect();
        let next = brings_back_the_keys(self.setup, phone, &self.secrets[opens].text, &messages, &what).await;
        next.client.log_out().await.unwrap();
        for secret in &self.secrets {
            if !secret.used.contains(&now) && !secret.maybe.contains(&now) {
                opens_nothing_of_it(phone, &secret.text, &what).await;
            }
        }
        self.took(opens, Some(true));
    }

    /// The user sets something new, and once more after they started over, now
    /// that nothing breaks any more.
    async fn ends_well(&mut self) {
        self.is_right().await;
        for starts_over in [false, true] {
            let n = self.new_secret();
            if starts_over || !self.holds().await {
                self.starts_over(n, [Breaks::Nothing; 2]).await;
            } else {
                self.sets(n, Breaks::Nothing).await;
            }
            assert_eq!(self.is_set, Some(n), "{}", self.story.what);
            self.is_right().await;
            let messages: Vec<&Message> = self.messages.iter().collect();
            brings_back(
                self.setup,
                &self.phone,
                &self.secrets[n].text,
                &messages,
                &self.story.what,
            )
            .await;
        }
    }
}

/// `secret` opens nothing of the identity that `phone` holds. What is left of
/// an earlier one may still be there.
async fn opens_nothing_of_it(phone: &Real<'_>, secret: &str, what: &str) {
    let secret = typed(secret, phone);
    let recovered = phone.client.recover(&secret).await.expect_err(what);
    assert!(
        [
            matrix_codes::RECOVERY_SECRET_WRONG,
            matrix_codes::CROSS_SIGNING_MISMATCH
        ]
        .contains(&recovered.code.as_str()),
        "{what}: {recovered:?}"
    );
    match phone.client.secret(&secret, RECORD_KEY_SECRET).await {
        Ok(None) => {}
        Ok(Some(key)) => {
            let key = BoundRecordKey::read_secret(std::str::from_utf8(key.expose()).unwrap()).expect(what);
            let held = phone.client.held_master_key().await.unwrap();
            assert_ne!(encode_master_key(&key.master_key), held.unwrap().as_str(), "{what}");
        }
        Err(error) => assert_eq!(error.code, matrix_codes::RECOVERY_SECRET_WRONG, "{what}"),
    }
}

async fn walks(setup: &Setup<'_, RealIdentityHarness>, seed: u64, steps: u64) -> BTreeMap<&'static str, usize> {
    let mut walk = Walk::new(setup, seed).await;
    for _ in 0..steps {
        walk.step().await;
        if walk.story.one_in(3) {
            walk.is_right().await;
        }
    }
    walk.ends_well().await;
    walk.story.did
}

#[test]
fn whatever_happens_the_account_comes_back() {
    let (seeds, steps) = how_far(60, 16);
    let mut did = BTreeMap::<&str, usize>::new();
    for seed in seeds.clone() {
        let harness = RealIdentityHarness::new();
        let setup = Setup::new(&harness);
        for (what, n) in block_on(walks(&setup, seed, steps)) {
            *did.entry(what).or_default() += n;
        }
    }
    println!("{seeds:?}, {steps} steps each: {did:#?}");
    let kinds = [
        "done",
        "broke off",
        "typed once, although it broke off",
        "refused",
        "moved",
        "moved with nothing that recovers the account for sure",
        "a key backup of another app",
        "nothing helps",
        "imported",
        "of an earlier identity",
        "missing",
    ];
    all_happened(&kinds, &did, &seeds);
}
