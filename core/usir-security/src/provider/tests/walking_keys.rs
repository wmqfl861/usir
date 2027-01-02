// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of the account of somebody with 12 words over the years: the
//! same as in `walking.rs`, for a key identity. The user replaces the key,
//! drops a new one again, starts over, and moves to other phones and back to
//! earlier ones, with the words or with a backup; and at any moment the
//! connection breaks, the phone cannot write something down, or the app is
//! closed.
//!
//! Whatever came before:
//!
//! - One key lets the user in, and its words alone bring back what the server
//!   has: every message, the identity that the contacts know, and the records
//!   of the chats.
//! - The keys from before open nothing of what is there now, and nothing that
//!   a phone sends gets to where they open it.
//! - The phone goes on by itself, and tells the user nothing that is not so:
//!   that somebody else has the key, or that messages are gone.
//! - The contacts see one key after another, and never that something is
//!   wrong.

use std::collections::BTreeMap;

use usir_types::error_codes::{USIR_AUTH_KEY_NOT_REGISTERED, USIR_AUTH_KEY_SUPERSEDED};
use usir_types::identity::{ChainComparison, MasterKeyBinding};
use usir_types::matrix::CreateRoom;

use super::moving::{front_of, take, written};
use super::recovering::{Message, Real};
use super::replacing::{QUIET, World, concerns};
use super::resetting::{on_the_same_phone, opened_again};
use super::setting_up::{DAY, reads_message, registered, try_to_write};
use super::walking::{Around, Breaks, Ended, Story, all_happened, how_far};
use super::*;
use crate::backup::body::BackupWriter;
use crate::backup::origin::Origin;
use crate::stored_key::{self, StoredKey};

/// A version of the key backup that the server has or had.
struct Version {
    name: String,
    /// The key that the account had when it was made, by its number.
    key: usize,
    /// That key has opened it at some time. Until then it is good for nothing
    /// without the phone that has made it.
    opens: bool,
}

/// A backup that the user has made.
struct Backup {
    body: Vec<u8>,
    /// Whose key is in it, by its number.
    key: usize,
    messages: Vec<Message>,
}

/// The user and what they have.
struct Walk<'a> {
    world: &'a World<'a>,
    story: Story,
    user: UserId,
    /// The phone that has the account.
    phone: Real<'a>,
    /// Those that the user has put away, with all that is on them.
    earlier: Vec<Real<'a>>,
    phones: u64,
    /// A contact.
    bob: Real<'a>,
    /// Every key whose words the user has seen, in the order they were made.
    keys: Vec<StoredKey>,
    /// Those that the server has taken, by their numbers. The last one lets the
    /// user in.
    taken: Vec<usize>,
    /// Those that the user has dropped before that, by their numbers.
    dropped: Vec<usize>,
    /// The master key of every identity that the account had, the present one
    /// last.
    identities: Vec<MasterKey>,
    versions: Vec<Version>,
    /// What the phone can read once it has done everything.
    messages: Vec<Message>,
    backups: Vec<Backup>,
    /// The phone has done everything, and nothing broke since.
    is_done: bool,
}

impl<'a> Walk<'a> {
    async fn new(world: &'a World<'a>, seed: u64) -> Self {
        let phone = registered(&world.setup, seed * 100).await;
        phone.client.sync_once(Duration::ZERO).await.unwrap();
        world.accounts.add_key_account(&phone.chain().await);
        let secrets = &*phone.identity.secrets;
        let mut first = StoredKey::read(secrets).await.unwrap().unwrap();
        first.set_registered();
        first.store(secrets).await.unwrap();
        let mut walk = Self {
            world,
            story: Story::new(seed),
            user: phone.user_id(),
            phone,
            earlier: Vec::new(),
            phones: seed * 100 + 1,
            bob: world.setup.regular_account("bob", seed * 100 + 1).await,
            keys: vec![first],
            taken: vec![0],
            dropped: Vec::new(),
            identities: Vec::new(),
            versions: Vec::new(),
            messages: Vec::new(),
            backups: Vec::new(),
            is_done: false,
        };
        walk.runs(Breaks::Nothing).await;
        walk
    }

    fn network(&self) -> &'a Network {
        &self.world.setup.harness.network
    }

    fn around(&self) -> Around<'a> {
        Around {
            network: self.network(),
            server: &self.world.setup.server,
            user: self.user.clone(),
        }
    }

    /// The number of the key that lets the user in.
    fn present(&self) -> usize {
        *self.taken.last().expect("a key")
    }

    /// The user has seen the words of `key`.
    fn knows(&mut self, key: StoredKey) {
        if !self.keys.iter().any(|known| known.is_same_as(&key)) {
            self.keys.push(key);
        }
    }

    /// Notes what the server has now.
    async fn look(&mut self) {
        for n in 0..self.keys.len() {
            if !self.taken.contains(&n) && self.world.lets_in(&self.keys[n]).await.is_ok() {
                self.taken.push(n);
                self.story.note(format!("  the server has key {n}"));
            }
        }
        let server = &self.world.setup.server;
        if let Some(shown) = server.shown_identity(&self.user) {
            let shown = self.network().master_key(&shown);
            if self.identities.last() != Some(&shown) {
                assert!(!self.identities.contains(&shown), "{}", self.story.what);
                self.identities.push(shown);
                self.story.note(format!("  identity {}", self.identities.len()));
            }
        }
        if let Some(backup) = server.key_backup(&self.user, None)
            && self.versions.iter().all(|known| known.name != backup.version)
        {
            self.story.note(format!("  key backup {}", backup.version));
            self.versions.push(Version {
                name: backup.version,
                key: self.present(),
                opens: false,
            });
        }
        for version in self.versions.iter_mut().filter(|version| !version.opens) {
            let recovery = self.keys[version.key].0.recovery().unwrap();
            version.opens = server.opens_key_backup(&self.user, &version.name, &recovery).unwrap();
        }
    }

    /// The versions of the key backup that have the room key of `message`.
    fn backed_up<'s>(&'s self, message: &'s Message) -> impl Iterator<Item = &'s Version> {
        let (server, (room, event)) = (&self.world.setup.server, message);
        self.versions
            .iter()
            .filter(move |version| server.is_backed_up(&self.user, &version.name, room, event) == Ok(true))
    }

    async fn holds(&self) -> bool {
        self.phone.client.held_master_key().await.unwrap().is_some()
    }

    /// What `ended` like that has left nothing to do, unless something broke.
    async fn is_done_with(&mut self, ended: &Ended<SetUp>, has_broken: bool) {
        self.story.note(format!("  {ended:?}, broken: {has_broken}"));
        self.look().await;
        let what = &self.story.what;
        self.is_done = match ended {
            Ended::Done(SetUp::Ready) => true,
            Ended::Done(set_up) => {
                // The app was closed when the server had just taken a new
                // identity, and has lost its keys.
                assert_eq!((*set_up, self.present()), (SetUp::NotHeld, 0), "{what}");
                assert!(!self.holds().await, "{what}");
                self.story.counts("lost the keys of a new identity");
                false
            }
            Ended::Failed(error) => {
                assert!(has_broken, "{what}: {error:?}");
                false
            }
            Ended::Closed => false,
        };
        if self.is_done {
            sync(self.world.setup.harness, &self.phone).await;
            self.is_whole().await;
        }
    }

    /// The phone has done everything: it reads every message, and what it sends
    /// and has goes with the present key.
    async fn is_whole(&mut self) {
        let what = self.story.what.clone();
        let identity = &self.phone.identity;
        let replacement = identity.replacement().await.expect(&what);
        assert_ne!(replacement, Replacement::UnderWay, "{what}");
        assert!(!self.phone.client.paused_for_key_rotation().unwrap(), "{what}");
        let here = self.keys[self.present()].is_here(&*identity.secrets).await;
        assert_eq!(here, Ok(true), "{what}");
        let held = identity.crypto.held_master_key().await.unwrap();
        assert_eq!(held.as_ref(), self.identities.last(), "{what}");
        for message in &self.messages {
            assert!(reads_message(&self.phone, message).await, "{what}: {message:?} is lost");
            let last = self.versions.last().filter(|last| last.opens).expect(&what);
            let is_there = self.backed_up(message).any(|version| version.name == last.name);
            assert!(is_there, "{what}: {message:?} is in no key backup that counts");
        }
        for concern in concerns(&self.phone).await {
            self.story.note(format!("  the user reads {concern:?}"));
            self.story.counts(match concern {
                Concern::KeyReplaced => "reads that the key is replaced",
                Concern::IdentityRebuilt => "reads that the identity is another one",
                _ => panic!("{what}: it says {concern:?}"),
            });
            identity.was_read(concern).await.unwrap();
        }
    }

    /// What the app does at every start and once a day.
    async fn runs(&mut self, breaks: Breaks) {
        self.story.note(format!("does what is left, {breaks:?}"));
        let server = self.world.reached_by(&self.phone);
        let set_up = self.phone.identity.set_up_with(&server, QUIET);
        let (ended, has_broken) = breaks.during(&self.around(), set_up).await;
        self.is_done_with(&ended, has_broken).await;
    }

    /// The user has a new key made, and writes its words down.
    async fn prepares(&mut self, breaks: Breaks) {
        self.story.note(format!("makes a new key, {breaks:?}"));
        let identity = &self.phone.identity;
        let before = identity.replacement().await.unwrap();
        let made = identity.prepare_replacement(MnemonicLanguage::English);
        let (ended, has_broken) = breaks.during(&self.around(), made).await;
        let what = &self.story.what;
        match ended {
            Ended::Done(key) => {
                assert_eq!(before, Replacement::None, "{what}");
                self.knows(key);
            }
            Ended::Failed(error) if has_broken => self.story.note(format!("  {error:?}")),
            Ended::Failed(error) => {
                let refused = match before {
                    Replacement::UnderWay => matrix_codes::KEY_ROTATION_UNDER_WAY,
                    Replacement::Prepared { .. } => codes::KEY_IDENTITY_EXISTS,
                    Replacement::None => panic!("{what}: {error:?}"),
                };
                assert_eq!(error.code, refused, "{what}");
            }
            Ended::Closed => {}
        }
    }

    /// The user puts the new key in the place of the present one, or goes on
    /// with that.
    async fn replaces(&mut self, breaks: [Breaks; 2]) {
        self.story
            .note(format!("replaces the key, {breaks:?}, {}", self.keys.len() - 1));
        let around = self.around();
        let mut before = self.phone.identity.replacement().await.unwrap();
        if before == (Replacement::Prepared { backed_up: false }) {
            let next = self
                .phone
                .identity
                .next_key()
                .await
                .unwrap()
                .expect("the one that waits");
            let key = next.public_key();
            self.knows(next);
            let noted = self.phone.identity.next_key_is_backed_up(&key);
            let (ended, has_broken) = breaks[0].during(&around, noted).await;
            match ended {
                Ended::Failed(error) => assert!(has_broken, "{}: {error:?}", self.story.what),
                _ => before = self.phone.identity.replacement().await.unwrap(),
            }
        }
        let server = self.world.reached_by(&self.phone);
        let replaced = self.phone.identity.replace_key(&server, QUIET);
        let (ended, has_broken) = breaks[1].during(&around, replaced).await;
        let what = &self.story.what;
        match (&ended, before) {
            (Ended::Failed(error), Replacement::None) if !has_broken => {
                assert_eq!(error.kind, ErrorKind::NotFound, "{what}: {error:?}");
            }
            (Ended::Failed(error), Replacement::Prepared { backed_up: false }) if !has_broken => {
                assert_eq!(error.code, stored_key::codes::BACKUP_UNCHECKED, "{what}: {error:?}");
            }
            _ => {
                let was = self.taken.len();
                self.is_done_with(&ended, has_broken).await;
                self.story.counts(match (self.is_done, self.taken.len() > was) {
                    (true, true) => "replaced",
                    (true, false) => "went on with replacing",
                    (false, true) => "broke off after the server had the key",
                    (false, false) => "broke off replacing",
                });
            }
        }
    }

    /// The user does not want the new key any more.
    async fn drops(&mut self, breaks: Breaks) {
        self.story.note(format!("drops the new key, {breaks:?}"));
        let identity = &self.phone.identity;
        let before = identity.replacement().await.unwrap();
        let next = identity.next_key().await.unwrap();
        let (ended, has_broken) = breaks.during(&self.around(), identity.discard_next_key()).await;
        self.story.note(format!("  {ended:?}"));
        let after = identity.replacement().await.unwrap();
        let what = &self.story.what;
        match ended {
            Ended::Done(()) => {
                assert_ne!(before, Replacement::UnderWay, "{what}");
                assert_eq!(after, Replacement::None, "{what}");
                if let Some(next) = next {
                    let known = self.keys.iter().position(|known| known.is_same_as(&next));
                    self.dropped.extend(known);
                    self.story.counts("dropped");
                }
            }
            Ended::Failed(error) if !has_broken => {
                assert_eq!(error.code, matrix_codes::KEY_ROTATION_UNDER_WAY, "{what}: {error:?}");
                assert_eq!(before, Replacement::UnderWay, "{what}");
                self.story.counts("too late to drop it");
            }
            _ => {}
        }
    }

    /// The user starts over with another encryption identity.
    async fn starts_over(&mut self, breaks: [Breaks; 2]) {
        self.story.note(format!("starts over, {breaks:?}"));
        let around = self.around();
        let identity = &self.phone.identity;
        let is_rotated = identity.own().await.unwrap().expect("the key").is_rotated();
        let before = identity.replacement().await.unwrap();
        let (started, has_broken) = breaks[0].during(&around, identity.start_reset(None)).await;
        self.story.note(format!("  {started:?}"));
        let was_done = std::mem::replace(&mut self.is_done, false);
        let what = &self.story.what;
        match started {
            Ended::Failed(error) if !has_broken => {
                if error.code == matrix_codes::KEY_ROTATION_UNDER_WAY {
                    assert!(!was_done, "{what}: {before:?}");
                } else {
                    assert_eq!(error.kind, ErrorKind::Unsupported, "{what}: {error:?}");
                    assert!(is_rotated, "{what}");
                    self.story.counts("may not start over");
                }
                self.is_done = was_done;
                return;
            }
            Ended::Done(ResetStarted::NeedsReauth(pending)) => {
                let server = &self.world.setup.server;
                let credential = server.reauth_credential(&self.user, &pending.uia_session).unwrap();
                let finish = identity.finish_reset(&pending, &credential);
                let (ended, has_broken) = breaks[1].during(&around, finish).await;
                self.story.note(format!("  {ended:?}"));
                if let Ended::Failed(error) = &ended {
                    assert!(has_broken, "{}: {error:?}", self.story.what);
                }
                self.story.counts(match ended {
                    Ended::Done(()) => "started over",
                    _ => "broke off starting over",
                });
            }
            _ => {}
        }
        self.look().await;
    }

    /// The user writes, in a new room or in one where they have written before.
    async fn writes(&mut self) {
        self.story.note("writes a message");
        let client = &self.phone.client;
        if self.phone.identity.is_half_reset().await.unwrap() {
            // The app holds it back until then.
            return;
        }
        let known = match self.messages.len() {
            0 => None,
            n => self.messages.get(self.story.below(n + 1)),
        };
        let room = match known {
            Some((room, _)) => room.clone(),
            None => {
                let room = client.create_room(CreateRoom::default()).await.unwrap();
                client.sync_once(Duration::ZERO).await.unwrap();
                room
            }
        };
        match try_to_write(&self.phone, &room).await {
            Err(error) => {
                let what = &self.story.what;
                assert_eq!(error.code, matrix_codes::KEY_ROTATION_UNDER_WAY, "{what}");
                assert!(!self.is_done, "{what}");
                self.story.counts("held back a message");
            }
            Ok(message) => {
                self.story.note(format!("  {}", message.1));
                let what = &self.story.what;
                for version in self.backed_up(&message) {
                    assert_eq!(
                        version.key,
                        self.present(),
                        "{what}: whoever has an earlier key reads it"
                    );
                }
                self.messages.push(message);
            }
        }
    }

    /// A phone with nothing on it.
    fn new_phone(&mut self) -> Real<'a> {
        self.phones += 1;
        self.world.setup.phone(self.phones)
    }

    /// The key that lets the user in on the phone with `secrets`: one that is
    /// there, or else the one whose words the user types.
    async fn key_for(&self, secrets: &dyn SecretStore) -> StoredKey {
        let submitted = StoredKey::read_submitted(secrets).await.unwrap();
        let here = StoredKey::read(secrets).await.unwrap();
        for key in [submitted, here].into_iter().flatten() {
            if self.world.lets_in(&key).await.is_ok() {
                return key;
            }
        }
        let words = mnemonic::to_text(&self.keys[self.present()].0.seed, word_list(MnemonicLanguage::English));
        let typed = StoredKey::from_mnemonic(&words, SERVER).unwrap();
        typed.as_known_here(secrets).await.unwrap()
    }

    /// The user logs in on `phone`, where they may have been before. The first
    /// try may break off.
    async fn logs_in(&self, phone: &Real<'a>, mut breaks: Breaks) -> Real<'a> {
        let (setup, what) = (&self.world.setup, &self.story.what);
        let secrets = &*phone.identity.secrets;
        let is_empty = stored_key::account(secrets).await.unwrap().is_none();
        loop {
            let key = self.key_for(secrets).await;
            assert_eq!(self.world.lets_in(&key).await.as_ref(), Ok(&self.user), "{what}");
            let client = setup.server.logged_in_client(self.user.localpart().unwrap()).await;
            let phone = on_the_same_phone(setup, phone, client);
            let identity = &phone.identity;
            let enters = async {
                let mut key = key.of_account(&self.user, &*identity.matrix, &*identity.crypto).await?;
                key.set_registered();
                key.store(&*identity.secrets).await
            };
            let (ended, has_broken) = breaks.during(&self.around(), enters).await;
            match ended {
                Ended::Done(()) => {
                    phone.client.sync_once(Duration::ZERO).await.unwrap();
                    return phone;
                }
                Ended::Failed(error) => assert!(has_broken, "{what}: {error:?}"),
                Ended::Closed => {}
            }
            // As the app does then.
            phone.client.log_out().await.unwrap();
            if is_empty {
                stored_key::delete(secrets, Some(&self.user)).await.unwrap();
            }
            breaks = Breaks::Nothing;
        }
    }

    /// The account is on `new` from now on. What only the last phone had is
    /// gone, unless the user `brings` it along.
    async fn moves_to(&mut self, new: Real<'a>, brings: &[Message]) {
        let old = std::mem::replace(&mut self.phone, new);
        old.client.log_out().await.unwrap();
        self.earlier.push(old);
        let messages = std::mem::take(&mut self.messages);
        for message in messages {
            if brings.contains(&message) || self.backed_up(&message).any(|version| version.opens) {
                self.messages.push(message);
            } else {
                assert!(!self.is_done, "{}: {message:?} is lost", self.story.what);
                self.story.counts("a message is lost with the phone");
            }
        }
        self.is_done = false;
    }

    /// The user takes a new phone and types the words.
    async fn types_the_words(&mut self) {
        let breaks = self.story.breaks(6);
        self.story.note(format!("types the words on a new phone, {breaks:?}"));
        let phone = self.new_phone();
        let new = self.logs_in(&phone, breaks).await;
        self.story.counts("typed the words on a new phone");
        self.moves_to(new, &[]).await;
        self.runs(self.story.breaks(40)).await;
    }

    /// The user goes back to a phone from before, or logs in again on the one
    /// that they have.
    async fn goes_back(&mut self) {
        let breaks = self.story.breaks(6);
        let n = self.story.below(self.earlier.len() + 1);
        self.story.note(format!(
            "logs in again on phone {n} of {}, {breaks:?}",
            self.earlier.len()
        ));
        let new = match self.earlier.get(n) {
            Some(phone) => self.logs_in(phone, breaks).await,
            None => self.logs_in(&self.phone, breaks).await,
        };
        self.story.counts("logged in again");
        self.moves_to(new, &[]).await;
        // It is the same phone.
        match n < self.earlier.len() - 1 {
            true => drop(self.earlier.remove(n)),
            false => drop(self.earlier.pop()),
        }
        self.runs(self.story.breaks(40)).await;
    }

    async fn makes_a_backup(&mut self) -> bool {
        self.story.note("makes a backup");
        let identity = &self.phone.identity;
        let front = match identity.backup_front(&self.user).await {
            Ok(front) => front,
            Err(error) => {
                let what = &self.story.what;
                assert_eq!(error.code, matrix_codes::KEY_ROTATION_UNDER_WAY, "{what}");
                assert!(!self.is_done, "{what}");
                self.story.counts("cannot make a backup");
                return false;
            }
        };
        let key = StoredKey::from_backup(&front).unwrap();
        let key = self.keys.iter().position(|known| known.is_same_as(&key));
        let key = key.expect("a key whose words the user has");
        assert_eq!(key, self.present(), "{}: it is good for nothing", self.story.what);
        let body = written(identity, BackupWriter::to_body(&front)).await.0;
        let mut messages = Vec::new();
        for message in &self.messages {
            if reads_message(&self.phone, message).await {
                messages.push(message.clone());
            }
        }
        self.backups.push(Backup { body, key, messages });
        true
    }

    /// `phone` takes the backup `n`.
    async fn takes_the_backup(&self, phone: &Real<'_>, n: usize) {
        let (backup, what) = (&self.backups[n], &self.story.what);
        let identity = Arc::new(restarted(&phone.identity));
        let origin = identity.backup_origin(&front_of(&backup.body)).await.expect(what);
        let expected = match backup.key == self.present() {
            true => Origin::Own,
            false => Origin::BeforeRotation,
        };
        assert_eq!(origin, expected, "{what}");
        let imported = take(&identity, &backup.body, origin).await.expect(what);
        assert!(!imported.damaged && !imported.needs_update, "{what}");
        for message in &backup.messages {
            assert!(reads_message(phone, message).await, "{what}: {message:?}");
        }
    }

    /// The user takes a new phone, with a backup from the present one.
    async fn takes_a_backup_along(&mut self) {
        if !self.makes_a_backup().await {
            return;
        }
        self.story.note("takes a new phone and imports it there");
        let phone = self.new_phone();
        let backup = self.backups.last().expect("the backup");
        let restored = phone.identity.restore_from_backup(&front_of(&backup.body)).await;
        assert_eq!(restored.unwrap().user_id, self.user, "{}", self.story.what);
        let new = self.logs_in(&phone, Breaks::Nothing).await;
        self.takes_the_backup(&new, self.backups.len() - 1).await;
        self.story.counts("took a backup along");
        let messages = backup.messages.clone();
        self.moves_to(new, &messages).await;
        self.runs(self.story.breaks(40)).await;
    }

    async fn imports_an_old_backup(&mut self) {
        let n = self.story.below(self.backups.len());
        self.story.note(format!("imports the backup {n}"));
        if !self.is_done {
            // The app asks for patience first.
            return;
        }
        self.takes_the_backup(&self.phone, n).await;
        sync(self.world.setup.harness, &self.phone).await;
        self.story.counts(match self.backups[n].key == self.present() {
            true => "imported a backup",
            false => "imported a backup of an earlier key",
        });
        for message in self.backups[n].messages.clone() {
            if !self.messages.contains(&message) {
                self.messages.push(message);
            }
        }
        self.is_whole().await;
    }

    /// The contact looks at the account, and may confirm what is new.
    async fn bob_looks(&mut self) {
        let seen = self.bob.check(&self.user).await;
        let verdict = seen.verdict();
        self.story.note(format!("Bob sees {verdict:?}"));
        let what = &self.story.what;
        match &seen.key_identity.as_ref().expect("a key identity").declaration {
            DeclarationStatus::Missing => assert!(!self.is_done, "{what}"),
            DeclarationStatus::Invalid { reason } => {
                assert_eq!(reason, "master_key_mismatch", "{what}");
                assert!(!self.is_done, "{what}");
                self.story.counts("Bob has to wait");
            }
            DeclarationStatus::Valid {
                chain,
                presented,
                master_key,
                ..
            } => {
                let is_wrong = matches!(chain, ChainComparison::Shorter | ChainComparison::Forked)
                    || *master_key == MasterKeyBinding::Replayed
                    || (*chain, *master_key) == (ChainComparison::Extended, MasterKeyBinding::Accepted);
                assert!(!is_wrong, "{what}: {seen:?}");
                if self.is_done {
                    assert_eq!(seen.master_key.as_ref(), self.identities.last(), "{what}");
                    assert_eq!(presented.key, self.keys[self.present()].public_key(), "{what}");
                }
                if self.story.one_in(2) {
                    self.bob.confirm(&seen).await;
                    self.story.counts("Bob confirms");
                }
            }
        }
    }

    /// What may come after a step that broke off, or any other.
    async fn goes_on(&mut self) {
        sync(self.world.setup.harness, &self.phone).await;
        match self.story.below(3) {
            0 => {}
            1 => {
                self.story.note("the app makes its modules anew");
                self.phone.identity = restarted(&self.phone.identity);
            }
            _ => {
                self.story.note("the app is opened again");
                self.phone = opened_again(&self.world.setup, &self.phone).await;
            }
        }
        self.look().await;
    }

    async fn step(&mut self) {
        let long = |story: &Story| story.breaks(40);
        match self.story.below(20) {
            0..=2 => self.writes().await,
            3 | 4 => {
                self.world.setup.harness.clock.advance(DAY);
                self.runs(long(&self.story)).await;
            }
            5 | 6 => self.prepares(self.story.breaks(2)).await,
            7..=10 => {
                let breaks = [self.story.breaks(2), long(&self.story)];
                self.replaces(breaks).await;
            }
            11 => self.drops(self.story.breaks(6)).await,
            12 | 13 => {
                let breaks = [self.story.breaks(8), self.story.breaks(20)];
                self.starts_over(breaks).await;
            }
            14 | 15 => self.types_the_words().await,
            16 => self.goes_back().await,
            17 => self.takes_a_backup_along().await,
            18 if !self.backups.is_empty() => self.imports_an_old_backup().await,
            _ => self.bob_looks().await,
        }
        self.goes_on().await;
    }

    /// The phone does what is left, and the user begins once more when it says
    /// that this is not enough.
    async fn finishes(&mut self) {
        self.runs(Breaks::Nothing).await;
        if !self.is_done {
            self.starts_over([Breaks::Nothing; 2]).await;
            self.runs(Breaks::Nothing).await;
        }
        assert!(self.is_done, "{}", self.story.what);
    }

    /// Whatever came before: the present key opens everything, no other one
    /// opens anything, and nobody is told that something is wrong.
    async fn is_right(&mut self) {
        self.story.note("is it right?");
        self.finishes().await;
        let what = self.story.what.clone();
        for (n, key) in self.keys.iter().enumerate() {
            let is_present = n == self.present();
            match self.world.lets_in(key).await {
                Ok(user) => assert!(is_present && user == self.user, "{what}: {n}"),
                Err(error) => {
                    let refused = match self.taken.contains(&n) {
                        true => USIR_AUTH_KEY_SUPERSEDED,
                        false => USIR_AUTH_KEY_NOT_REGISTERED,
                    };
                    assert_eq!((is_present, &*error.code), (false, refused), "{what}: {n}");
                }
            }
            // What a new key opens has been there since the replacement began.
            if self.taken.contains(&n) || self.dropped.contains(&n) {
                let recovery = key.0.recovery().unwrap();
                let opens = self.phone.client.opens_recovery_key(&recovery).await.expect(&what);
                assert_eq!(opens, is_present, "{what}: {n}");
            }
        }
        self.bob_looks().await;

        // The words are all that another phone needs.
        let (room, record) = dm();
        let sealed = self.phone.identity.seal(CTX, &room, &record).await.expect(&what);
        let declared = self.network().profile(&self.user);
        let phone = self.new_phone();
        let next = self.logs_in(&phone, Breaks::Nothing).await;
        let set_up = next.identity.set_up_with(&self.world.reached_by(&next), QUIET).await;
        assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
        let held = next.identity.crypto.held_master_key().await.unwrap();
        assert_eq!(held.as_ref(), self.identities.last(), "{what}");
        assert_eq!(self.network().profile(&self.user), declared, "{what}");
        assert_eq!(concerns(&next).await, [], "{what}");
        let opened = next.identity.unseal(CTX, &room, &sealed).await.expect(&what);
        assert_eq!(opened, Unsealed::Record(record), "{what}");
        for message in &self.messages {
            assert!(reads_message(&next, message).await, "{what}: {message:?} is lost");
        }
        next.client.log_out().await.unwrap();
        self.look().await;
        assert_eq!(held.as_ref(), self.identities.last(), "{what}");
    }

    /// Nothing breaks any more: the user can still start over, as long as they
    /// have not replaced the key, and replace that.
    async fn ends_well(&mut self) {
        self.is_right().await;
        if self.present() == 0 {
            let before = self.identities.len();
            self.starts_over([Breaks::Nothing; 2]).await;
            assert_eq!(self.identities.len(), before + 1, "{}", self.story.what);
            self.is_right().await;
        }
        let before = self.taken.len();
        self.prepares(Breaks::Nothing).await;
        self.replaces([Breaks::Nothing; 2]).await;
        assert_eq!(self.taken.len(), before + 1, "{}", self.story.what);
        self.is_right().await;
    }
}

async fn walks(world: &World<'_>, seed: u64, steps: u64) -> BTreeMap<&'static str, usize> {
    let mut walk = Walk::new(world, seed).await;
    for _ in 0..steps {
        walk.step().await;
        if walk.story.one_in(4) {
            walk.is_right().await;
        }
    }
    walk.ends_well().await;
    walk.story.did
}

#[test]
fn whatever_happens_the_words_bring_the_account_back() {
    let (seeds, steps) = how_far(40, 16);
    let mut did = BTreeMap::<&str, usize>::new();
    for seed in seeds.clone() {
        let harness = RealIdentityHarness::new();
        let world = World::new(&harness);
        for (what, n) in block_on(walks(&world, seed, steps)) {
            *did.entry(what).or_default() += n;
        }
    }
    println!("{seeds:?}, {steps} steps each: {did:#?}");
    let kinds = [
        "replaced",
        "broke off after the server had the key",
        "reads that the key is replaced",
        "started over",
        "broke off starting over",
        "may not start over",
        "typed the words on a new phone",
        "logged in again",
        "took a backup along",
        "imported a backup",
        "Bob confirms",
    ];
    all_happened(&kinds, &did, &seeds);
}
