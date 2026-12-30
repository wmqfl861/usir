// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of two people and their chat over the years, with everything
//! that the core has: they move to other phones and back to earlier ones,
//! start over with another encryption identity, replace their keys, close the
//! app, and have no network or no server for a while.
//!
//! Whatever came before, once both apps are open and reach the server:
//!
//! - each phone has set itself up, and tells its user nothing that is not so;
//! - the chat is there. It asks about the other one only when that one has
//!   another identity by now, or when this phone has nothing to go by;
//! - once both have answered, each hears what the other writes;
//! - what one of them wrote is with the other, unless it was lost with a
//!   phone.

use std::collections::{BTreeMap, BTreeSet};

use usir_dm::engine::{ChatAlert, ChatState, Registered};
use usir_dm::view::{self, ChatView};
use usir_security::b64;
use usir_security::mnemonic::{self, Language};
use usir_security::provider::SetUp;
use usir_security::seed::IdentitySeed;
use usir_security::stored_key::StoredKey;
use usir_types::archive::Window;
use usir_types::identity::{ContactAction, IdentityPublicKey, IdentityVerdict, Registration};
use usir_types::server_api::CodeAddress;
use usir_types::{Archive, ConversationId, ErrorKind, IdentityProvider, MasterKey, Rng, Timestamp};

use super::modules::{SECOND, TENTH, said, start_chat, takes, time_goes_by, waiting};
use super::*;
use crate::SystemClock;
use crate::test_phone::{BOB, NAME};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = HOUR.saturating_mul(24);

/// Who somebody is for the server.
enum Is {
    /// The owner of this address, and what brings the keys back.
    Regular { mail: &'static str, password: String },
    /// Whoever has these words.
    Key { words: String },
}

/// One of the two, and what they have.
struct Person<'a> {
    world: &'a World,
    name: &'static str,
    is: Is,
    /// `None` while the app is closed on `phone`.
    app: Option<App>,
    phone: Option<Phone>,
    /// Those that the user has put away.
    earlier: Vec<Phone>,
    /// How many messages they have written.
    count: usize,
    /// Those that are on the present phone.
    wrote: Vec<String>,
    /// What any of their phones has shown of the other one.
    read: BTreeSet<String>,
    passwords: usize,
}

/// The key that the user types the words of.
fn typed(words: &str) -> StoredKey {
    StoredKey::from_mnemonic(words, NAME).unwrap()
}

impl<'a> Person<'a> {
    async fn new(world: &'a World, name: &'static str, mail: &'static str, is_key: bool) -> Self {
        let app = Self::opens_on(world, Phone::new(world)).await;
        let is = if is_key {
            let seed = IdentitySeed::from_bytes([name.len() as u8; 16]);
            let key = seed.identity_key().public_key();
            world
                .server
                .add_key_account(&[IdentityPublicKey::new(b64::encode(&key))]);
            Is::Key {
                words: mnemonic::to_text(&seed, Language::English).to_string(),
            }
        } else {
            Is::Regular {
                mail,
                password: String::new(),
            }
        };
        let mut person = Self {
            world,
            name,
            is,
            app: Some(app),
            phone: None,
            earlier: Vec::new(),
            count: 0,
            wrote: Vec::new(),
            read: BTreeSet::new(),
            passwords: 0,
        };
        person.logs_in(person.app()).await;
        person.app().has_set_up(SetUp::Ready).await;
        person.app().chats_are_set_up(world).await;
        if let Is::Regular { .. } = person.is {
            let next = person.next_password();
            person.app().online.set_recovery(&next).await.unwrap();
            person.is = Is::Regular { mail, password: next };
        }
        person
    }

    fn next_password(&mut self) -> String {
        self.passwords += 1;
        format!("{} has a kite, number {}", self.name, self.passwords)
    }

    fn app(&self) -> &App {
        self.app.as_ref().expect("an app that is open")
    }

    async fn opens_on(world: &World, phone: Phone) -> App {
        // Another number for every app: each one begins at another time.
        let rng = SeededRng::new(world.clock.now().as_millis() as u64 + 1);
        App::open_with(world, phone, rng).await
    }

    /// The user logs in on the phone of `app`.
    async fn logs_in(&self, app: &App) {
        match &self.is {
            Is::Regular { mail, .. } => self.world.log_in(&app.account, mail).await.unwrap(),
            Is::Key { words } => app.logins().log_in_with_key(typed(words)).await.unwrap(),
        }
    }

    async fn opens(&mut self) {
        if let Some(phone) = self.phone.take() {
            self.app = Some(Self::opens_on(self.world, phone).await);
        }
    }

    async fn closes(&mut self) {
        if let Some(app) = self.app.take() {
            // It may have to say goodbye to the other phone.
            let phone = takes(self.world, TENTH, app.close()).await.0;
            self.phone = Some(phone);
        }
    }

    /// The app is open, and there is nothing in its way.
    async fn is_there(&mut self) {
        self.world.server.set_reachable(true);
        self.opens().await;
        self.app().host.set_network(NetworkState::Wifi);
        self.app().host.set_lifecycle(LifecycleState::Foreground);
    }

    /// What the messages of `chat` on this phone say.
    async fn says(&self, app: &App, chat: &ConversationId) -> Vec<String> {
        let archive = app.account.state().archive.expect("an archive");
        match archive.conversation(chat).await.unwrap() {
            Some(_) => said(&*archive, chat).await,
            None => Vec::new(),
        }
    }

    /// Notes what the phone has.
    async fn looks(&mut self, chat: &ConversationId) {
        let says = self.says(self.app(), chat).await;
        let (mine, others): (Vec<_>, Vec<_>) = says.into_iter().partition(|text| text.starts_with(self.name));
        self.wrote = mine;
        self.read.extend(others);
    }

    /// What the app shows of `chat`.
    async fn shown(&self, chat: &ConversationId) -> Option<ChatView> {
        let archive = self.app().account.state().archive?;
        let rows = view::chats(archive, Arc::new(SystemClock)).next().await?;
        rows.into_iter().map(|row| row.chat).find(|shown| shown.id == *chat)
    }

    async fn identity(&self) -> MasterKey {
        self.app().holds().await
    }
}

struct Walk<'a> {
    world: &'a World,
    rng: SeededRng,
    chat: ConversationId,
    both: [Person<'a>; 2],
    begun: Timestamp,
    story: String,
    did: BTreeMap<String, usize>,
}

impl<'a> Walk<'a> {
    async fn new(world: &'a World, seed: u64) -> Self {
        let kinds = [seed % 2 == 0, seed / 2 % 2 == 0];
        let alice = Person::new(world, "Alice", ALICE, kinds[0]).await;
        let bob = Person::new(world, "Bob", BOB, kinds[1]).await;
        let chat = start_chat(alice.app(), bob.app()).await;
        Self {
            world,
            rng: SeededRng::new(seed),
            chat,
            both: [alice, bob],
            begun: world.clock.now(),
            story: format!("seed {seed}, keys {kinds:?}"),
            did: BTreeMap::new(),
        }
    }

    fn below(&self, n: u64) -> u64 {
        self.rng.next_u64() % n
    }

    fn note(&mut self, what: impl std::fmt::Display) {
        let at = self.world.clock.now().saturating_duration_since(self.begun);
        self.story.push_str(&format!("\n{:>9.1}  {what}", at.as_secs_f64()));
    }

    fn counts(&mut self, what: impl Into<String>) {
        *self.did.entry(what.into()).or_default() += 1;
    }

    async fn passes(&mut self, time: Duration) {
        let step = match time {
            _ if time <= SECOND * 10 => TENTH * 2,
            _ if time <= MINUTE => SECOND,
            _ if time <= HOUR => MINUTE,
            _ => HOUR / 2,
        };
        let end = self.world.clock.now().saturating_add(time);
        while self.world.clock.now() < end {
            time_goes_by(self.world, step).await;
        }
    }

    /// Lets time go by until `so`, which does not take longer than that.
    async fn within(&self, what: &str, limit: Duration, so: impl AsyncFn(&Self) -> bool) {
        assert!(self.is_within(limit, so).await, "{what} does not happen in {limit:?}");
    }

    async fn is_within(&self, limit: Duration, so: impl AsyncFn(&Self) -> bool) -> bool {
        let begun = self.world.clock.now();
        let mut steps = 0u32;
        while !so(self).await {
            if self.world.clock.now().saturating_duration_since(begun) >= limit {
                return false;
            }
            steps += 1;
            let step = match steps {
                0..200 => TENTH,
                200..1000 => SECOND,
                _ => SECOND * 10,
            };
            time_goes_by(self.world, step).await;
        }
        true
    }

    async fn writes(&mut self, n: usize) {
        let person = &mut self.both[n];
        if person.app.is_none() {
            return;
        }
        person.count += 1;
        let text = format!("{} {}", person.name, person.count);
        let content = json!({ "msgtype": "m.text", "body": text });
        let content = content.as_object().unwrap().clone();
        let chat = &self.chat;
        let sent = person
            .app()
            .online
            .with(|modules| async move { modules.chats.send(chat, content, None).await })
            .await;
        match sent {
            Ok(_) => self.note(format!("writes “{text}”")),
            Err(error) => {
                self.note(format!("cannot write “{text}”: {error:?}"));
                self.counts(format!("cannot write: {}", error.code));
            }
        }
    }

    /// Notes what both phones have.
    async fn looks(&mut self) {
        for n in 0..2 {
            if self.both[n].app.is_some() {
                let chat = self.chat.clone();
                self.both[n].looks(&chat).await;
            }
        }
    }

    /// The user opens the chat, and says that they know the other one when the
    /// app asks that.
    async fn answers(&mut self, n: usize) -> Vec<ChatAlert> {
        let chat = self.chat.clone();
        let person = &self.both[n];
        let name = person.name;
        let modules = person.app().modules().await;
        let _open = match modules.chats.open(&chat).await {
            Ok(open) => open,
            Err(error) => {
                assert_eq!(error.kind, ErrorKind::NotFound, "{error:?}");
                self.note(format!("{name} has no chat"));
                return Vec::new();
            }
        };
        drop(modules);
        self.passes(SECOND * 2).await;
        let person = &self.both[n];
        let view = person.shown(&chat).await.expect("the chat");
        if view.alerts.is_empty() {
            return Vec::new();
        }
        let modules = person.app().modules().await;
        let peer = view.peer.clone().expect("the peer");
        let registered = modules.chats.registered(peer.clone()).await.unwrap();
        let check = modules.identity.check_contact(&peer).await;
        let check = match check {
            Ok(check) => check,
            Err(error) => {
                self.note(format!("{name} sees {:?}, and cannot look: {error:?}", view.alerts));
                return view.alerts;
            }
        };
        let registration = match &registered {
            Registered::Nothing => Registration::None,
            Registered::Asked(key) | Registered::Key(key) => Registration::Key(key),
            Registered::Lost => Registration::Lost,
        };
        let asks = check.action(registration) == ContactAction::Ask;
        let mut says = "waits";
        if asks && check.verdict() != IdentityVerdict::Unbound {
            let confirmed = modules.identity.confirm_contact(&peer, &check.shown().unwrap()).await;
            confirmed.unwrap();
            says = "confirms";
        }
        let verdict = check.verdict();
        self.note(format!(
            "{name} sees {:?}, {verdict:?}, {registered:?}: {says}",
            view.alerts
        ));
        for alert in &view.alerts {
            self.counts(format!("{alert:?}"));
        }
        view.alerts
    }

    /// The account goes on on a phone with nothing on it, with what the server
    /// has.
    async fn takes_a_new_phone(&mut self, n: usize) {
        let phone = Phone::new(self.world);
        self.note(format!("{} takes a new phone", self.both[n].name));
        self.goes_on_on(n, phone).await;
        self.counts("new phone");
    }

    async fn goes_back(&mut self, n: usize) {
        if self.both[n].earlier.is_empty() {
            return;
        }
        let which = self.below(self.both[n].earlier.len() as u64) as usize;
        self.note(format!("{} goes back to phone {which}", self.both[n].name));
        let phone = self.both[n].earlier.remove(which);
        self.goes_on_on(n, phone).await;
        self.counts("earlier phone");
    }

    async fn goes_on_on(&mut self, n: usize, phone: Phone) {
        self.both[n].is_there().await;
        let new = Person::opens_on(self.world, phone).await;
        self.both[n].logs_in(&new).await;
        self.connects(&new).await;
        self.passes(SECOND * self.below(3) as u32).await;
        if let Is::Regular { password, .. } = &self.both[n].is
            && new.login().device.crypto.held_master_key().await.unwrap() != Some(self.both[n].identity().await)
        {
            let restored = new.online.restore_from_server(Some(password)).await;
            let room_keys = match restored {
                Ok(room_keys) => room_keys,
                Err(error) => panic!("{error:?}"),
            };
            room_keys.await.unwrap();
        }
        self.passes(SECOND * self.below(3) as u32).await;
        let chat = self.chat.clone();
        self.both[n].looks(&chat).await;
        new.account.complete_takeover().await.unwrap();
        let old = self.both[n].app.replace(new).expect("the app on the old phone");
        self.within("the old phone hears of it", MINUTE * 10, async |_| {
            stands(&old.account).0 == Phase::ReadOnly
        })
        .await;
        let shown = self.both[n].says(&old, &self.chat).await;
        let name = self.both[n].name;
        self.both[n]
            .read
            .extend(shown.into_iter().filter(|text| !text.starts_with(name)));
        let phone = takes(self.world, TENTH, old.close()).await.0;
        self.both[n].earlier.push(phone);
    }

    /// The user starts over with another encryption identity.
    async fn starts_over(&mut self, n: usize) {
        self.is_ready(n).await;
        let name = self.both[n].name;
        let before = self.both[n].identity().await;
        let next = self.both[n].next_password();
        let person = &mut self.both[n];
        let app = person.app();
        let secret = match &person.is {
            Is::Regular { .. } => Some(&*next),
            Is::Key { .. } => None,
        };
        let started = app.online.reset_identity(&app.logins(), secret).await;
        match started {
            Ok(None) => {}
            Ok(Some(reauth)) => {
                self.world.clock.advance(MINUTE);
                reauth.send_code().await.unwrap();
                let Is::Regular { mail, password } = &mut person.is else {
                    panic!("a key signs for it");
                };
                let to = CodeAddress::Email((*mail).to_owned());
                let code = self.world.server.last_code(&to).unwrap();
                reauth.verify_code(&code, None).await.unwrap();
                *password = next;
            }
            Err(error) => {
                assert_eq!(error.kind, ErrorKind::Unsupported, "{error:?}");
                self.note(format!("{name} may not start over"));
                self.counts("may not start over");
                return;
            }
        }
        assert_ne!(self.both[n].identity().await, before);
        self.note(format!("{name} has started over"));
        self.counts("started over");
    }

    async fn replaces_the_key(&mut self, n: usize) {
        if let Is::Regular { .. } = self.both[n].is {
            return;
        }
        self.is_ready(n).await;
        let person = &mut self.both[n];
        let name = person.name;
        let key = person.app().prepares().await;
        person.app().replaces().await.unwrap();
        person.is = Is::Key {
            words: key.words().unwrap().join(" "),
        };
        self.note(format!("{name} has replaced the key"));
        self.counts("replaced the key");
    }

    async fn connects(&self, app: &App) {
        let shown = app.online.connection();
        self.within("a connection", HOUR, async |_| *shown.borrow() == Connection::Connected)
            .await;
    }

    /// The phone has done everything.
    async fn is_ready(&mut self, n: usize) {
        self.both[n].is_there().await;
        self.connects(self.both[n].app()).await;
        let set_up = self.both[n].app().modules().await.set_up;
        self.within("a phone that is set up", HOUR, async |_| {
            *set_up.borrow() == Some(SetUp::Ready)
        })
        .await;
    }

    /// Notes everything that the phones have of the chat.
    async fn tells_all(&mut self) {
        for n in 0..2 {
            let archive = self.both[n].app().account.state().archive.unwrap();
            let latest = Window::Latest { limit: 200 };
            let messages = archive.messages(&self.chat, latest).await.unwrap();
            let waits = waiting(self.both[n].app(), &self.chat).await;
            self.note(format!("{} has:", self.both[n].name));
            for message in messages {
                self.note(format!(
                    "    {} {:?} {} {}",
                    message.id, message.event_id, message.sender, message.content
                ));
            }
            self.note(format!("  waits: {waits:?}"));
            let modules = self.both[n].app().modules().await;
            let peer = self.both[1 - n].app().user_id();
            let last = modules.identity.last_check(&peer).await.unwrap();
            self.note(format!("  last check: {last:?}"));
            let registered = modules.chats.registered(peer.clone()).await.unwrap();
            self.note(format!("  registered: {registered:?}"));
            let shown = self.both[n].shown(&self.chat).await;
            self.note(format!("  shows: {shown:?}"));
            let held = self.both[n].identity().await;
            self.note(format!("  own: {held:?}, {:?}", self.both[n].app().login().device_id));
            let devices = modules.login.device.matrix.devices(&peer).await.unwrap();
            self.note(format!("  devices of the other: {devices:?}"));
        }
    }

    async fn step(&mut self) {
        let n = self.below(2) as usize;
        let name = self.both[n].name;
        let is_open = self.both[n].app.is_some();
        match self.below(24) {
            0..=7 => self.writes(n).await,
            8 if is_open => {
                self.note(format!("{name} closes the app"));
                self.both[n].closes().await;
            }
            8 | 9 => {
                self.note(format!("{name} opens the app"));
                self.both[n].opens().await;
            }
            10 if is_open => {
                let network = self.both[n].app().host.network().borrow().is_online();
                self.note(format!("{name} has a network: {}", !network));
                self.both[n].app().host.set_network(match network {
                    true => NetworkState::Offline,
                    false => NetworkState::Wifi,
                });
            }
            11 => {
                self.note("the server is away");
                self.world.server.set_reachable(false);
            }
            12 | 13 => {
                self.note("the server is there");
                self.world.server.set_reachable(true);
            }
            14 if is_open => {
                self.answers(n).await;
            }
            15 | 16 => {
                let time = [SECOND * 5, MINUTE, HOUR, DAY][self.below(4) as usize];
                self.note(format!("{time:?} pass"));
                self.passes(time).await;
            }
            17 | 18 => self.takes_a_new_phone(n).await,
            19 => self.goes_back(n).await,
            20 | 21 => self.starts_over(n).await,
            22 | 23 => self.replaces_the_key(n).await,
            _ => {}
        }
        self.passes(TENTH * self.below(20) as u32).await;
        self.looks().await;
    }

    /// Whatever came before, the two can talk to each other.
    async fn is_right(&mut self) {
        self.note("is it right?");
        for n in 0..2 {
            self.is_ready(n).await;
        }
        self.passes(MINUTE * 2).await;
        for _ in 0..3 {
            for n in 0..2 {
                let alerts = self.answers(n).await;
                let is_refused = alerts.contains(&ChatAlert::IdentityRefused);
                assert!(!is_refused, "{alerts:?}");
            }
            self.passes(SECOND * 5).await;
        }
        for n in 0..2 {
            self.writes(n).await;
            let (writer, text) = (&self.both[n], self.both[n].count);
            let text = format!("{} {text}", writer.name);
            let is_there = async |walk: &Self| {
                let other = &walk.both[1 - n];
                other.says(other.app(), &walk.chat).await.contains(&text)
            };
            if !self.is_within(HOUR * 3, is_there).await {
                self.tells_all().await;
                panic!("“{text}” does not get to the other one");
            }
        }
        for n in 0..2 {
            let what = "the receipts";
            self.within(what, HOUR * 3, async |walk| {
                waiting(walk.both[n].app(), &walk.chat).await.is_empty()
            })
            .await;
        }
        self.looks().await;
        for n in 0..2 {
            let (writer, reader) = (&self.both[n], &self.both[1 - n]);
            let lost: Vec<_> = writer
                .wrote
                .iter()
                .filter(|text| !reader.read.contains(*text))
                .collect();
            if !lost.is_empty() {
                let lost = format!("{lost:?} never came");
                self.tells_all().await;
                panic!("{lost}");
            }
            let shown = writer.shown(&self.chat).await.expect("the chat");
            assert_eq!(
                (shown.state, &*shown.alerts),
                (ChatState::Active, &[][..]),
                "{}",
                self.story
            );
        }
    }
}

impl Drop for Walk<'_> {
    fn drop(&mut self) {
        println!("{}\n", self.story);
    }
}

async fn walks(seed: u64, steps: u64) -> BTreeMap<String, usize> {
    let world = World::new();
    let mut walk = Walk::new(&world, seed).await;
    for n in 1..=steps {
        walk.step().await;
        if n % 5 == 0 {
            walk.is_right().await;
        }
    }
    walk.is_right().await;
    std::mem::take(&mut walk.did)
}

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).map_or(otherwise, |value| value.parse().expect("a number"))
}

#[tokio::test]
async fn whatever_happens_the_two_can_talk() {
    let (from, count) = (number("WALK_FROM", 0), number("WALKS", 4));
    let steps = number("STEPS", 10);
    let mut did = BTreeMap::<String, usize>::new();
    for seed in from..from + count {
        for (what, n) in walks(seed, steps).await {
            *did.entry(what).or_default() += n;
        }
    }
    println!("{did:#?}");
}
