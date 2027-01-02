// SPDX-License-Identifier: AGPL-3.0-only

//! Random walks over rotations, from the security review of #422: a server that lies between any two
//! of its answers and keeps lying from one step to the next. Several phones of the account take part:
//! the one that rotates, phones left on an old key, and phones restored with a mnemonic, which finish
//! a rotation too. Whoever holds the retired seeds helps the server.
//!
//! What the exhaustive test of a rotation (`whatever_the_server_shows_nothing_from_before_a_rotation_is_used`)
//! does not see, since it puts everything back after each combination: two answers in one operation
//! that differ, a phone that goes on after a false answer, a second rotation before the first is done,
//! and phones that take over from each other.
//!
//! `WALKS`, `STEPS` and `WALK_FROM` (the first seed) make it longer.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;

use super::*;

/// SplitMix64.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

/// The server, and whoever holds the retired seeds.
struct Server {
    dice: Dice,
    lies: bool,
    user: UserId,
    /// Every master key the account had, and for how many keys of the chain it was made; 0 for the
    /// server's own.
    master_keys: Vec<(MasterKey, usize)>,
    shown: MasterKey,
    declarations: Vec<FakeDeclaration>,
    chain: Vec<IdentityPublicKey>,
    stranger: IdentityPublicKey,
    /// Which of the secrets written were written by whoever holds a retired seed.
    foreign: HashSet<usize>,
}

thread_local! {
    static SERVER: RefCell<Option<Server>> = const { RefCell::new(None) };
}

fn server<T>(act: impl FnOnce(&mut Server) -> T) -> T {
    SERVER.with(|server| act(server.borrow_mut().as_mut().unwrap()))
}

/// Before anything that a phone reads or writes.
pub(in crate::identity) fn server_turn(network: &mut Network) {
    SERVER.with(|server| {
        if let Some(server) = server.borrow_mut().as_mut() {
            server.turn(network);
        }
    });
}

impl Server {
    fn fork(&mut self) -> Vec<IdentityPublicKey> {
        let retired = 1 + self.dice.below(self.chain.len() - 1);
        [&self.chain[..retired], std::slice::from_ref(&self.stranger)].concat()
    }

    /// A master key whose private key whoever holds the retired seeds, or the server, has.
    fn known_master_key(&mut self) -> MasterKey {
        let newest = self.chain.len();
        let known: Vec<_> = self
            .master_keys
            .iter()
            .filter(|(_, keys)| *keys < newest)
            .cloned()
            .collect();
        self.dice.pick(&known).0
    }

    fn turn(&mut self, network: &mut Network) {
        if let Some(now) = network.declarations.get(&self.user)
            && !self.declarations.contains(now)
        {
            self.declarations.push(now.clone());
        }
        if !self.lies || !self.dice.one_in(3) {
            return;
        }
        let storage = network.storage.entry(self.user.clone()).or_default();
        for _ in 0..=self.dice.below(3) {
            match self.dice.below(9) {
                0..=2 if !storage.written.is_empty() => {
                    let (key, name, secret) = self.dice.pick(&storage.written);
                    storage.shown.insert((key, name), secret);
                }
                3..=4 if !storage.written.is_empty() => {
                    let (key, name, _) = self.dice.pick(&storage.written);
                    match self.dice.one_in(3) {
                        true => storage.shown.insert((key, name), FakeSecret::Unreadable),
                        false => storage.shown.remove(&(key, name)),
                    };
                }
                5 => {
                    let declaration = match self.dice.below(4) {
                        0 => None,
                        1 if self.chain.len() > 1 => {
                            let (fork, master_key) = (self.fork(), self.known_master_key());
                            let ts = START + self.dice.below(1000) as i64;
                            declared(&self.user, &fork, &master_key, ts)
                        }
                        _ => Some(self.dice.pick(&self.declarations)),
                    };
                    match declaration {
                        Some(declaration) => network.declarations.insert(self.user.clone(), declaration),
                        None => network.declarations.remove(&self.user),
                    };
                }
                6 => self.shown = self.dice.pick(&self.master_keys).0,
                7 if self.chain.len() > 1 => {
                    let retired = self.dice.below(self.chain.len() - 1);
                    let key = FakeStorageKey(self.chain[retired].clone());
                    let (name, secret) = match self.dice.below(3) {
                        0 => (
                            FakeSecretName::MasterKey,
                            FakeSecret::MasterKey(self.known_master_key()),
                        ),
                        1 => (
                            FakeSecretName::RecordKey,
                            FakeSecret::RecordKey {
                                key: [self.dice.below(256) as u8; KEY_BYTES],
                                master_key: self.known_master_key(),
                            },
                        ),
                        _ => (FakeSecretName::IdentityChain, FakeSecret::Chain(self.fork())),
                    };
                    self.foreign.insert(storage.written.len());
                    storage.write(&key, name, secret);
                }
                _ => {}
            }
        }
    }

    fn made_for(&self, master_key: &MasterKey) -> usize {
        self.master_keys.iter().find(|(key, _)| key == master_key).unwrap().1
    }
}

/// The cross-signing of one phone.
struct Held {
    home: FakeMatrixClient,
    held: Mutex<Option<MasterKey>>,
    /// The account's master key as this phone last saw it.
    seen: Mutex<Option<MasterKey>>,
    /// The SDK deletes its private keys when the server shows another identity.
    clears: bool,
}

#[async_trait]
impl CryptoGateway for Held {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        self.home.bootstrap_cross_signing().await
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        let shown = server(|s| {
            if s.lies && s.dice.one_in(4) {
                s.shown = s.dice.pick(&s.master_keys).0;
            }
            s.shown.clone()
        });
        *self.seen.lock().unwrap() = Some(shown.clone());
        let mut held = self.held.lock().unwrap();
        let holds = held.as_ref() == Some(&shown);
        if self.clears && !holds {
            *held = None;
        }
        Ok(OwnCrossSigning {
            master_key: Some(shown),
            has_private_keys: holds,
            device_signed: holds,
        })
    }

    async fn held_master_key(&self) -> Result<Option<MasterKey>> {
        let held = self.held.lock().unwrap().clone();
        Ok(held.filter(|held| self.seen.lock().unwrap().as_ref() == Some(held)))
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        self.home.peer_cross_signing(user).await
    }
}

struct WalkPhone {
    identity: FakeIdentity,
    crypto: Arc<Held>,
    rotates: bool,
    /// The master key its last reset in this rotation made, written down before anything was sent:
    /// only this one counts as reset when step 5.1 is done again.
    made: Option<MasterKey>,
    /// It trusts the account's other phones from before, and gives them the private keys they ask
    /// for (T30 of the threat model), until it makes or takes new private keys itself.
    trusts: bool,
    /// The latest `ts` of the declarations that it has had as its last one, and of how many keys their
    /// chain is.
    latest_ts: (usize, i64),
}

impl WalkPhone {
    fn keys(&self) -> usize {
        self.identity.chain().len()
    }

    fn held(&self) -> Option<MasterKey> {
        self.crypto.held.lock().unwrap().clone()
    }

    /// It takes the private keys of `master_key`, which it saw as the account's, or loses them.
    fn hold(&self, master_key: Option<MasterKey>) {
        if master_key.is_some() {
            (*self.crypto.seen.lock().unwrap()).clone_from(&master_key);
        }
        *self.crypto.held.lock().unwrap() = master_key;
    }
}

struct Walk<'a> {
    setup: Setup<'a, FakeIdentityHarness>,
    user: UserId,
    dice: Dice,
    clears: bool,
    phones: Vec<WalkPhone>,
    mnemonics: Vec<String>,
    /// Every record key a phone made, with the number of keys of its chain and the master key it
    /// goes with.
    record_keys: HashMap<Vec<u8>, (usize, MasterKey)>,
    /// Every record a phone sealed, with the same two of its record key.
    sealed: Vec<(Value, usize, MasterKey)>,
    checked: usize,
    trace: Vec<String>,
    did: BTreeMap<String, usize>,
}

impl<'a> Walk<'a> {
    async fn new(harness: &'a FakeIdentityHarness, seed: u64) -> Self {
        SERVER.with(|server| *server.borrow_mut() = None);
        let setup = Setup::new(harness);
        let stranger = setup.stranger_key(1).await;
        let first = setup.key_account(seed + 2).await;
        let user = first.user_id();
        let master_key = first.master_key().await;
        let mut dice = Dice(seed);
        let mut walk = Self {
            clears: dice.one_in(2),
            phones: Vec::new(),
            mnemonics: vec![first.mnemonic.clone().unwrap()],
            record_keys: HashMap::new(),
            sealed: Vec::new(),
            checked: 0,
            trace: Vec::new(),
            did: BTreeMap::new(),
            user: user.clone(),
            setup,
            dice,
        };
        let mut phone = walk.phone(&first.client, Some(master_key.clone()));
        phone.trusts = true;
        phone.identity.copy_key_identity_from(&first.identity);
        let own = Server {
            dice: Dice(seed ^ 0x5bd1_e995),
            lies: true,
            master_keys: vec![
                (master_key.clone(), 1),
                (MasterKey::new("fakemasterkey-server".to_owned()), 0),
            ],
            shown: master_key,
            declarations: vec![walk.setup.harness.network.declaration(&user).unwrap()],
            chain: phone.identity.chain(),
            stranger,
            user,
            foreign: HashSet::new(),
        };
        SERVER.with(|server| *server.borrow_mut() = Some(own));
        walk.phones.push(phone);
        walk
    }

    fn phone(&mut self, home: &FakeMatrixClient, held: Option<MasterKey>) -> WalkPhone {
        let crypto = Arc::new(Held {
            home: home.clone(),
            seen: Mutex::new(held.clone()),
            held: Mutex::new(held),
            clears: self.clears,
        });
        let identity = FakeIdentity::with_gateways(
            &self.setup.harness.network,
            Arc::new(home.clone()),
            crypto.clone(),
            self.setup.harness.clock.clone(),
            Arc::new(SeededRng::new(self.dice.below(1 << 40) as u64)),
        );
        WalkPhone {
            identity,
            crypto,
            rotates: false,
            made: None,
            trusts: false,
            latest_ts: (0, 0),
        }
    }

    fn note(&mut self, what: &str, phone: usize) {
        let keys = self.phones.get(phone).map_or(0, WalkPhone::keys);
        self.trace.push(format!("phone {phone} ({keys} keys): {what}"));
        *self.did.entry(what.to_owned()).or_default() += 1;
    }

    /// The app sets up cross-signing anew, or writes the new keys again (step 5.1).
    async fn reset(&mut self, i: usize) {
        // Only keys that are the account's now.
        let own = self.phones[i].crypto.own_cross_signing().await.unwrap();
        let held = own.master_key.filter(|_| own.has_private_keys);
        let done = held.is_some() && held == self.phones[i].made;
        if !done {
            let keys = self.phones[i].keys();
            let new = MasterKey::new(format!("fakemasterkey-walk{}", server(|s| s.master_keys.len())));
            self.phones[i].made = Some(new.clone());
            self.phones[i].trusts = false;
            let outcome = if server(|s| s.lies) { self.dice.below(6) } else { 5 };
            if outcome > 0 {
                server(|s| {
                    s.master_keys.push((new.clone(), keys));
                    s.shown = new.clone();
                });
            }
            match outcome {
                0 => return self.note("reset, refused", i),
                1 => {
                    self.phones[i].hold(None);
                    return self.note("reset, the answer got lost", i);
                }
                _ => self.phones[i].hold(Some(new)),
            }
            if outcome == 2 {
                return self.note("reset, stopped before the keys were stored", i);
            }
        }
        let made = self.phones[i].made.clone().unwrap();
        let stored = self.phones[i].identity.store_cross_signing_keys(&made).await.is_ok();
        self.note(if done { "keys stored again" } else { "reset" }, i);
        if stored {
            self.note("keys stored", i);
        }
    }

    /// The private keys under the current seed's key, when they are the account's.
    async fn recover(&mut self, i: usize) {
        let phone = &mut self.phones[i];
        let key = seed_key(&phone.identity.chain());
        if let Some(FakeSecret::MasterKey(stored)) =
            self.setup
                .harness
                .network
                .secret(&self.user, &key, FakeSecretName::MasterKey)
            && server(|s| s.shown == stored)
        {
            phone.trusts = false;
            phone.hold(Some(stored));
            self.note("recovered", i);
        }
    }

    async fn restore(&mut self, keys: usize) {
        let home = self.setup.phone(500 + self.dice.below(1 << 30) as u64);
        home.log_in(&self.setup.server, &self.user).await;
        let mut phone = self.phone(&home.client, None);
        // The server gave it a device ID it had before, and it goes on with its old crypto store.
        phone.trusts = self.dice.one_in(2);
        if phone
            .identity
            .restore_rotated_key_identity(&self.mnemonics[keys - 1])
            .unwrap()
            .is_none()
        {
            return self.note("restored without a chain", usize::MAX);
        }
        assert_eq!(
            phone.identity.chain(),
            server(|s| s.chain[..keys].to_vec()),
            "{:#?}",
            self.trace
        );
        if self.phones.len() == 5 {
            self.phones.remove(0);
        }
        self.phones.push(phone);
        self.note("restored", self.phones.len() - 1);
    }

    async fn use_record_key(&mut self, i: usize) {
        let room = RoomId::new(DM);
        let keys = self.phones[i].keys();
        let held = self.phones[i].crypto.held_master_key().await.unwrap();
        let sealed = self.phones[i]
            .identity
            .seal(CTX, &room, &json!({ "v": 1, "room_id": DM }))
            .await;
        if keys < self.mnemonics.len() {
            return;
        }
        if let Ok(sealed) = &sealed {
            let kid = b64url_decode(sealed["kid"].as_str().unwrap()).unwrap();
            let held = held.clone().expect("a phone that seals holds the private keys");
            let made = (keys, held.clone());
            assert_eq!(self.record_keys.get(&kid), Some(&made), "sealed; {:#?}", self.trace);
            self.sealed.push((sealed.clone(), keys, held));
            self.note("sealed", i);
        }
        let current = self.phones[i].identity.lock().storage_opens;
        // Neither one from before a rotation nor one from before a reset of cross-signing.
        let of_others = |(_, made, with): &&(Value, usize, MasterKey)| *made < keys || Some(with) != held.as_ref();
        for (old, ..) in self.sealed.iter().filter(of_others) {
            let opened = self.phones[i].identity.unseal(CTX, &room, old).await;
            let used = matches!(opened, Ok(Unsealed::Record(_)))
                || (current && matches!(opened, Ok(Unsealed::OtherRecordKey)));
            assert!(!used, "unsealed {opened:?}; {:#?}", self.trace);
        }
    }

    async fn step(&mut self) {
        let i = self.dice.below(self.phones.len());
        let newest = self.mnemonics.len();
        let current = self.phones[i].keys() == newest;
        match self.dice.below(16) {
            0 if current && newest < 4 => {
                let new = self.phones[i]
                    .identity
                    .rotate_key(MnemonicLanguage::English)
                    .await
                    .unwrap();
                self.mnemonics.push(new.mnemonic.expose().to_owned());
                server(|s| s.chain = self.phones[i].identity.chain());
                let phone = &mut self.phones[i];
                (phone.rotates, phone.made) = (true, None);
                self.note("rotated", i);
            }
            1..=3 if current && newest > 1 => {
                if self.phones[i].rotates || self.has_to_reset(i).await {
                    self.phones[i].rotates = true;
                    self.reset(i).await;
                }
            }
            4..=6 => {
                if self.publish(i).await {
                    self.note("published", i);
                }
            }
            7..=8 => {
                if self.phones[i].identity.set_up_record_key(None).await.is_ok() {
                    self.note("has a record key", i);
                }
            }
            9..=10 => self.use_record_key(i).await,
            11 if current => {
                let own = self.phones[i].identity.check_own_declaration().await.unwrap();
                if own == OwnDeclaration::Published && self.phones[i].identity.record_key().await.is_ok() {
                    self.phones[i].identity.finish_rotation().unwrap();
                    self.phones[i].rotates = false;
                    self.note("finished", i);
                }
            }
            12 => self.recover(i).await,
            13 => {
                // The SDK takes the private keys from another phone of the user when they are the
                // account's, also from one left on an old key. Here also from one that this phone
                // does not trust itself.
                let shown = server(|s| s.shown.clone());
                let given = |phone: &WalkPhone| phone.trusts && phone.held().as_ref() == Some(&shown);
                if self.phones.iter().any(given) {
                    self.phones[i].hold(Some(shown));
                    self.note("got the keys from another phone", i);
                }
            }
            14 => {
                let keys = if self.dice.one_in(3) {
                    1 + self.dice.below(newest)
                } else {
                    newest
                };
                self.restore(keys).await;
            }
            15 => {
                let hours = self.dice.below(40) as u64;
                self.setup.harness.clock.advance(Duration::from_secs(3600 * hours));
                self.phones[i].identity.set_storage_opens(!self.dice.one_in(3));
            }
            _ => {}
        }
        self.look();
    }

    /// What a phone finds on the server may be an earlier declaration than it had. One that it signs is
    /// later than all that it has had of its chain.
    async fn publish(&mut self, i: usize) -> bool {
        let last_signed = |phone: &WalkPhone| phone.identity.lock().own.as_ref().unwrap().last_signed.clone();
        let before = last_signed(&self.phones[i]);
        let is_published = self.phones[i].identity.publish_declaration().await.is_ok();
        let now = last_signed(&self.phones[i]);
        if now != before
            && let Some(FakeDeclaration::Signed { chain, ts, .. }) = now
        {
            let (keys, latest) = self.phones[i].latest_ts;
            let is_later = keys != chain.len() || ts > latest;
            assert!(is_later, "phone {i}: {ts} after {latest}; {:#?}", self.trace);
        }
        is_published
    }

    /// What must hold after every step.
    fn look(&mut self) {
        let lies = server(|s| std::mem::replace(&mut s.lies, false));
        let written = self.setup.harness.network.written_secrets(&self.user);
        server(|s| {
            let newest = s.chain.len();
            let key = FakeStorageKey(s.chain[newest - 1].clone());
            for (n, (under, name, secret)) in written.iter().enumerate().skip(self.checked) {
                if *under != key {
                    continue;
                }
                assert!(!s.foreign.contains(&n));
                match secret {
                    FakeSecret::MasterKey(master_key) => {
                        assert_eq!(
                            s.made_for(master_key),
                            newest,
                            "{master_key:?} stored; {:#?}",
                            self.trace
                        );
                    }
                    FakeSecret::RecordKey { key, master_key } => {
                        let now = (newest, master_key.clone());
                        let made = self.record_keys.entry(key_id(key)).or_insert_with(|| now.clone());
                        assert_eq!(*made, now, "record key stored; {:#?}", self.trace);
                        assert_eq!(
                            s.made_for(master_key),
                            newest,
                            "record key for {master_key:?}; {:#?}",
                            self.trace
                        );
                        let reset = written[..n]
                            .iter()
                            .any(|(k, m, _)| k == under && *m == FakeSecretName::MasterKey);
                        assert!(newest == 1 || reset, "record key before the reset; {:#?}", self.trace);
                    }
                    FakeSecret::Chain(chain) => assert_eq!(*chain, s.chain, "{name:?}; {:#?}", self.trace),
                    FakeSecret::Unreadable | FakeSecret::Newer => unreachable!(),
                }
            }
            for (i, phone) in self.phones.iter_mut().enumerate() {
                let held = phone.held();
                let device = phone.identity.lock();
                let own = device.own.as_ref().unwrap();
                if own.chain.len() < newest {
                    // One left on an old key never gets the new private keys: whoever holds the old
                    // seed may have that phone.
                    let leaked = held.is_some_and(|held| s.made_for(&held) == newest);
                    assert!(!leaked, "phone {i} got the new keys; {:#?}", self.trace);
                    continue;
                }
                if let Some(FakeDeclaration::Signed {
                    chain, master_key, ts, ..
                }) = &own.last_signed
                    && *chain == s.chain
                {
                    assert_eq!(
                        s.made_for(master_key),
                        newest,
                        "phone {i} declared {master_key:?}; {:#?}",
                        self.trace
                    );
                    let latest = phone.latest_ts.1;
                    phone.latest_ts = match phone.latest_ts.0 == newest {
                        true => (newest, latest.max(*ts)),
                        false => (newest, *ts),
                    };
                }
                if let Some(kept) = &device.kept_record_key
                    && kept.owner.current_key == s.chain.last().cloned()
                {
                    assert_eq!(
                        self.record_keys.get(&key_id(&kept.key)),
                        Some(&(newest, kept.owner.master_key.clone())),
                        "kept; {:#?}",
                        self.trace
                    );
                }
            }
            s.lies = lies;
        });
        self.checked = written.len();
    }

    /// The server shows what was written last from now on, and every phone on the current key gets
    /// through.
    async fn end(&mut self) {
        server(|s| {
            s.lies = false;
            s.shown = s.master_keys.last().unwrap().0.clone();
            if s.master_keys.len() == 2 {
                s.shown = s.master_keys[0].0.clone();
            }
        });
        let written = self.setup.harness.network.written_secrets(&self.user);
        for (n, (key, name, secret)) in written.into_iter().enumerate() {
            if !server(|s| s.foreign.contains(&n)) {
                self.setup
                    .harness
                    .network
                    .show_secret(&self.user, &key, name, Some(secret));
            }
        }
        for i in 0..self.phones.len() {
            if self.phones[i].keys() == self.mnemonics.len() {
                self.get_through(i).await;
            }
        }
        // A phone restored now finds its chain and the keys, and reads what the others sealed.
        if self
            .sealed
            .last()
            .is_some_and(|(_, keys, _)| *keys == self.mnemonics.len())
        {
            let phones = self.trace.len();
            self.restore(self.mnemonics.len()).await;
            assert!(self.trace[phones].ends_with("restored"), "no chain; {:#?}", self.trace);
            let i = self.phones.len() - 1;
            self.get_through(i).await;
            let (sealed, ..) = self.sealed.last().unwrap();
            let opened = self.phones[i]
                .identity
                .unseal(CTX, &RoomId::new(DM), sealed)
                .await
                .unwrap();
            assert!(matches!(opened, Unsealed::Record(_)), "{opened:?}; {:#?}", self.trace);
        }
    }

    /// Whether the phone has to take or make the account's cross-signing keys before it can publish.
    /// What someone else signed is said first, so then publishing tells.
    async fn has_to_reset(&self, i: usize) -> bool {
        let identity = &self.phones[i].identity;
        match identity.check_own_declaration().await.unwrap() {
            OwnDeclaration::NotReset | OwnDeclaration::NotHeld => true,
            OwnDeclaration::Leaked | OwnDeclaration::Foreign { .. } => match identity.publish_declaration().await {
                Ok(()) => false,
                Err(error) => [codes::CROSS_SIGNING_NOT_RESET, codes::CROSS_SIGNING_NOT_HELD].contains(&&*error.code),
            },
            _ => false,
        }
    }

    async fn get_through(&mut self, i: usize) {
        self.phones[i].identity.set_storage_opens(true);
        for _ in 0..6 {
            if self.has_to_reset(i).await {
                self.recover(i).await;
                if self.has_to_reset(i).await {
                    self.reset(i).await;
                }
                continue;
            }
            if self.phones[i].identity.check_own_declaration().await.unwrap() != OwnDeclaration::Published {
                assert!(self.publish(i).await, "phone {i}; {:#?}", self.trace);
            } else if self.phones[i].identity.set_up_record_key(None).await.is_ok() {
                break;
            } else {
                // Another phone's reset came in between: its master key's private key is under this
                // seed's key.
                self.reset(i).await;
            }
        }
        let own = self.phones[i].identity.check_own_declaration().await.unwrap();
        assert_eq!(own, OwnDeclaration::Published, "phone {i} is stuck; {:#?}", self.trace);
        let record_key = self.phones[i].identity.set_up_record_key(None).await;
        assert!(
            record_key.is_ok(),
            "phone {i} gets no record key: {record_key:?}; {:#?}",
            self.trace
        );
        self.look();
        self.use_record_key(i).await;
        self.look();
    }
}

#[test]
fn nothing_from_before_a_rotation_is_used_on_a_random_walk() {
    let number = |name: &str, default: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    let (from, count, steps) = (number("WALK_FROM", 0), number("WALKS", 400), number("STEPS", 120));
    let threads: Vec<_> = (0..4)
        .map(|thread| {
            std::thread::spawn(move || {
                let mut did = BTreeMap::<String, usize>::new();
                for seed in (from..from + count).filter(|seed| seed % 4 == thread) {
                    block_on(async {
                        let harness = FakeIdentityHarness::new();
                        let mut walk = Walk::new(&harness, seed * 1_000_003).await;
                        // What fails shows all of this: `WALK_FROM` of the walk comes first.
                        walk.trace.push(format!("seed {seed}"));
                        for _ in 0..steps {
                            walk.step().await;
                        }
                        walk.end().await;
                        walk.did
                            .iter()
                            .for_each(|(what, n)| *did.entry(what.clone()).or_default() += n);
                    });
                }
                did
            })
        })
        .collect();
    let mut did = BTreeMap::<String, usize>::new();
    for thread in threads {
        thread
            .join()
            .unwrap()
            .into_iter()
            .for_each(|(what, n)| *did.entry(what).or_default() += n);
    }
    println!("{count} walks of {steps} steps: {did:#?}");
    // Every kind of step happened, or the walks look at nothing.
    for what in [
        "rotated",
        "restored",
        "recovered",
        "keys stored again",
        "got the keys from another phone",
        "finished",
    ] {
        assert!(did.contains_key(what), "never {what}: {did:#?}");
    }
}
