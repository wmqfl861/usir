// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of two people and their chat over the years, with everything
//! that the core has: they move to other phones and back to earlier ones, lose
//! one, start over with another encryption identity and replace their keys. The
//! app may be closed in the middle of that, the server or the network gone, and
//! an answer lost. They do what anybody would who goes by what the app shows.
//!
//! Whatever came before, once both apps are open and reach the server:
//!
//! - each phone gets the account, without more than the user was told to keep,
//!   and has nothing to say about it that is not so;
//! - the chat is there. It asks about the other one when that one has another
//!   identity than the user knows, and then it always does, but not without
//!   that;
//! - once both have answered, each hears what the other writes, and once;
//! - what one of them wrote is with the other, unless it was lost with a
//!   phone.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;

use usir_dm::engine::{ChatAlert, ChatState, Registered};
use usir_dm::view::{self, ChatView};
use usir_security::b64;
use usir_security::mnemonic::{self, Language};
use usir_security::provider::{Concern, Recovery, Replacement, SetUp};
use usir_security::seed::IdentitySeed;
use usir_security::stored_key::StoredKey;
use usir_types::archive::Window;
use usir_types::identity::{ContactAction, IdentityPublicKey, IdentityVerdict, Registration};
use usir_types::matrix::codes;
use usir_types::server_api::CodeAddress;
use usir_types::{Archive, ConversationId, ErrorKind, IdentityProvider, MasterKey, Result, Rng, Timestamp, UsirError};

use super::modules::{SECOND, TENTH, said, start_chat, time_goes_by, waiting};
use super::*;
use crate::SystemClock;
use crate::online::security::{Encryption, Security};
use crate::test_phone::{BOB, NAME, by_mail};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = HOUR.saturating_mul(24);

/// Who somebody is for the server, and what they have written down. While they
/// change that, the new one comes first, and any may be the one that counts.
enum Is {
    /// The owner of this address, and what brings the keys back.
    Regular { mail: &'static str, passwords: Vec<String> },
    /// Whoever has these words.
    Key { words: Vec<String> },
}

/// What gets in the way while a user does something, after so many turns of
/// everything that is at work, or so many answers of the server.
#[derive(Clone, Copy, Debug)]
enum Trouble {
    Closed(u32),
    NoServer(u32, Duration),
    NoNetwork(u32, Duration),
    NoAnswer(u32),
}

/// What became of something that a user did; `None` when the app was closed
/// before it was done.
type Went<T = ()> = Option<Result<T>>;

/// One of the two, and what they have.
struct Person {
    name: &'static str,
    is: Is,
    /// The app on the phone that has the account, while it is open, and that
    /// phone while it is not.
    app: Option<App>,
    phone: Option<Phone>,
    /// Those that the user has put away.
    earlier: Vec<Phone>,
    /// The identity by which the user knows the other one.
    knows: Option<MasterKey>,
    /// Their phone may ask once more: they are back on an earlier one, which
    /// knows the other one by an earlier identity, or on one that cannot open
    /// what the account has of its chats.
    may_ask_again: bool,
    /// They have begun to replace the keys that open that, and the phone may
    /// not have made it anew yet.
    is_renewing: bool,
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

/// Lets everything else that is at work have its turn so often.
async fn turns(many: u32) {
    for _ in 0..many {
        tokio::task::yield_now().await;
    }
}

async fn opens_on(world: &World, phone: Phone) -> App {
    // Another number for every app: each one begins at another time.
    let rng = SeededRng::new(world.clock.now().as_millis() as u64 + 1);
    App::open_with(world, phone, rng).await
}

impl Person {
    fn new(world: &World, name: &'static str, mail: &'static str, is_key: bool) -> Self {
        let is = if is_key {
            let seed = IdentitySeed::from_bytes([name.len() as u8; 16]);
            let key = IdentityPublicKey::new(b64::encode(&seed.identity_key().public_key()));
            world.server.add_key_account(&[key]);
            Is::Key {
                words: vec![mnemonic::to_text(&seed, Language::English).to_string()],
            }
        } else {
            Is::Regular {
                mail,
                passwords: Vec::new(),
            }
        };
        Self {
            name,
            is,
            app: None,
            phone: Some(Phone::new(world)),
            earlier: Vec::new(),
            knows: None,
            may_ask_again: false,
            is_renewing: false,
            count: 0,
            wrote: Vec::new(),
            read: BTreeSet::new(),
            passwords: 0,
        }
    }

    fn next_password(&mut self) -> String {
        self.passwords += 1;
        format!("{} has a kite, number {}", self.name, self.passwords)
    }

    fn app(&self) -> &App {
        self.app.as_ref().expect("an app that is open")
    }

    /// Notes what the phone of `app` shows of `chat`.
    async fn looks(&mut self, app: &App, chat: &ConversationId) {
        let Some(archive) = app.account.state().archive else {
            return;
        };
        let says = match archive.conversation(chat).await.unwrap() {
            Some(_) => said(&*archive, chat).await,
            None => Vec::new(),
        };
        let mut once = BTreeSet::new();
        assert!(says.iter().all(|text| once.insert(text)), "twice the same: {says:?}");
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
}

struct Walk<'a> {
    world: &'a World,
    rng: SeededRng,
    chat: ConversationId,
    both: [Person; 2],
    begun: Timestamp,
    story: String,
    did: BTreeMap<String, usize>,
}

impl<'a> Walk<'a> {
    async fn new(world: &'a World, seed: u64) -> Self {
        let kinds = [seed.is_multiple_of(2), (seed / 2).is_multiple_of(2)];
        let mut walk = Self {
            world,
            rng: SeededRng::new(seed),
            chat: ConversationId::new(""),
            both: [
                Person::new(world, "Alice", ALICE, kinds[0]),
                Person::new(world, "Bob", BOB, kinds[1]),
            ],
            begun: world.clock.now(),
            story: format!("seed {seed}, keys {kinds:?}"),
            did: BTreeMap::new(),
        };
        for n in 0..2 {
            walk.is_ready(n).await;
        }
        let [alice, bob] = &walk.both;
        walk.chat = start_chat(alice.app(), bob.app()).await;
        for n in 0..2 {
            walk.both[n].knows = Some(walk.both[1 - n].app().holds().await);
        }
        walk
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

    // -----------------------------------------------------------------------
    // Time, and what gets in the way

    async fn passes(&self, time: Duration) {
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

    /// Lets time go by, faster and faster, until `action` is done.
    async fn as_time_goes_by<T>(&self, action: impl Future<Output = T>) -> T {
        let time = async {
            for n in 0..2000 {
                let step = match n {
                    0..100 => TENTH,
                    100..400 => SECOND,
                    _ => SECOND * 20,
                };
                time_goes_by(self.world, step).await;
            }
        };
        tokio::select! {
            biased;
            done = action => done,
            () = time => panic!("it goes on for ever"),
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

    fn some_turns(&self) -> u32 {
        let most = 4 << self.below(10);
        self.below(most) as u32
    }

    fn some_trouble(&self) -> Option<Trouble> {
        let time = [SECOND, SECOND * 20, MINUTE * 5][self.below(3) as usize];
        match self.below(10) {
            0..=2 => Some(Trouble::Closed(self.some_turns())),
            3 => Some(Trouble::NoServer(self.some_turns(), time)),
            4 => Some(Trouble::NoNetwork(self.some_turns(), time)),
            5 => Some(Trouble::NoAnswer(self.below(30) as u32)),
            _ => None,
        }
    }

    /// What becomes of `action`, which a user does in `app`, when `trouble`
    /// gets in the way.
    async fn tries<T>(
        &self,
        app: &App,
        trouble: &mut Option<Trouble>,
        action: impl Future<Output = Result<T>>,
    ) -> Went<T> {
        let (world, trouble) = (self.world, trouble.take());
        let comes = async {
            match trouble {
                Some(Trouble::Closed(after)) => return turns(after).await,
                Some(Trouble::NoServer(after, time)) => {
                    turns(after).await;
                    world.server.set_reachable(false);
                    world.clock.sleep(time).await;
                    world.server.set_reachable(true);
                }
                Some(Trouble::NoNetwork(after, time)) => {
                    turns(after).await;
                    app.host.set_network(NetworkState::Offline);
                    world.clock.sleep(time).await;
                    app.host.set_network(NetworkState::Wifi);
                }
                Some(Trouble::NoAnswer(after)) => world.server.lose_answer_after(after),
                None => {}
            }
            std::future::pending().await
        };
        tokio::select! {
            biased;
            done = self.as_time_goes_by(action) => Some(done),
            () = comes => None,
        }
    }

    async fn is_closed(&self, app: App) -> Phone {
        // It may have to say goodbye to the other phone.
        self.as_time_goes_by(app.close()).await
    }

    /// There is nothing in the way of the app.
    fn is_well(&self, app: &App) {
        self.world.server.set_reachable(true);
        app.host.set_network(NetworkState::Wifi);
        app.host.set_lifecycle(LifecycleState::Foreground);
    }

    async fn connects(&self, app: &App) {
        let shown = app.online.connection();
        self.within("a connection", HOUR, async |_| *shown.borrow() == Connection::Connected)
            .await;
    }

    // -----------------------------------------------------------------------
    // The account

    async fn closes(&mut self, n: usize) {
        if let Some(app) = self.both[n].app.take() {
            self.both[n].phone = Some(self.is_closed(app).await);
        }
    }

    async fn opens(&mut self, n: usize) {
        if let Some(phone) = self.both[n].phone.take() {
            self.both[n].app = Some(opens_on(self.world, phone).await);
        }
    }

    /// What the app says about the keys of the account, once it knows.
    async fn security(&self, app: &App) -> Security {
        let is_known = |now: &Security| !matches!(now.encryption, Encryption::Unknown | Encryption::SettingUp);
        let known = || app.online.security().next().now_or_never().flatten().filter(is_known);
        self.within("the state of the keys", HOUR * 3, async |_| known().is_some())
            .await;
        known().expect("what was there just now")
    }

    /// The user logs in on the phone of `app`.
    async fn logs_in(&mut self, n: usize, app: &App, trouble: &mut Option<Trouble>) -> Went {
        let words = match &self.both[n].is {
            Is::Regular { mail, .. } => {
                let granted = self.world.grant(mail).await;
                let (server, by) = (self.world.address(), by_mail(mail));
                return self
                    .tries(app, trouble, app.account.enter(&server, &granted, &by))
                    .await;
            }
            Is::Key { words } => words.clone(),
        };
        let logins = app.logins();
        let mut went = None;
        for words in words {
            went = self.tries(app, trouble, logins.log_in_with_key(typed(&words))).await;
            match &went {
                // It is not the one that counts.
                Some(Err(error)) if !error.kind.is_retryable() => {
                    self.note(format!("    not with those words: {error:?}"))
                }
                _ => break,
            }
        }
        went
    }

    /// The user types what brings the keys back, if the app says that it needs
    /// that.
    async fn restores(&mut self, n: usize, app: &App, trouble: &mut Option<Trouble>) -> Went {
        let Is::Regular { passwords, .. } = &self.both[n].is else {
            // The phone does it by itself, once it has the account.
            return Some(Ok(()));
        };
        if self.security(app).await.encryption != Encryption::NotHeld {
            return Some(Ok(()));
        }
        for password in passwords.clone() {
            let restores = async { app.online.restore_from_server(Some(&password)).await?.await };
            match self.tries(app, trouble, restores).await {
                Some(Ok(_)) => {
                    if let Is::Regular { passwords, .. } = &mut self.both[n].is {
                        *passwords = vec![password];
                    }
                    return Some(Ok(()));
                }
                Some(Err(error)) if !error.kind.is_retryable() => {
                    self.note(format!("    not with “{password}”: {error:?}"));
                }
                went => return went.map(|went| went.map(drop)),
            }
        }
        let what = "nothing that the user has brings the keys back";
        Some(Err(UsirError::new(
            ErrorKind::Conflict,
            codes::RECOVERY_SECRET_WRONG,
            what,
        )))
    }

    /// The user brings the account to the phone of `app`, in as many steps as
    /// it takes. One of them has some trouble. Gives the app as it is then.
    async fn brings_it_to(&mut self, n: usize, mut app: App, mut trouble: Option<Trouble>) -> App {
        let (mut after, mut restores_first) = (self.below(3), self.below(4) != 0);
        for _ in 0..12 {
            self.is_well(&app);
            let mut now = trouble.take_if(|_| after == 0);
            after = after.saturating_sub(1);
            let went = match stands(&app.account).0 {
                Phase::SignedIn => {
                    // It may not have heard yet that another phone has it.
                    let shown = app.online.connection();
                    let is_over = || stands(&app.account).0 != Phase::SignedIn;
                    self.within("a word of the server", HOUR, async |_| {
                        is_over() || *shown.borrow() == Connection::Connected
                    })
                    .await;
                    if !is_over() {
                        return app;
                    }
                    Some(Ok(()))
                }
                Phase::SignedOut | Phase::ReadOnly => self.logs_in(n, &app, &mut now).await,
                Phase::TakeoverPending if restores_first => {
                    restores_first = false;
                    self.connects(&app).await;
                    self.restores(n, &app, &mut now).await
                }
                Phase::TakeoverPending => self.tries(&app, &mut now, app.account.complete_takeover()).await,
                Phase::ArchiveUnavailable => panic!("the archive is lost"),
            };
            match went {
                Some(Ok(())) => {}
                Some(Err(error)) => {
                    self.note(format!("    it fails: {error:?}"));
                    self.passes(SECOND * 5).await;
                }
                None => {
                    self.note("    the app is closed meanwhile");
                    app = opens_on(self.world, self.is_closed(app).await).await;
                }
            }
        }
        panic!("the account does not come to the phone: {:?}", stands(&app.account));
    }

    /// The phone has done everything, and so has the user.
    async fn is_ready(&mut self, n: usize) {
        for _ in 0..8 {
            self.opens(n).await;
            let app = self.both[n].app.take().expect("an app that is open");
            let app = self.brings_it_to(n, app, None).await;
            self.connects(&app).await;
            let went = self.restores(n, &app, &mut None).await;
            if let Some(Err(error)) = went {
                self.note(format!("    {} cannot get the keys back: {error:?}", self.both[n].name));
                self.both[n].app = Some(app);
                assert_eq!(error.code, codes::RECOVERY_SECRET_WRONG);
                panic!("the user has to start over");
            }
            let set_up = app.modules().await.set_up;
            self.within("a phone that is set up", HOUR * 3, async |_| {
                *set_up.borrow() == Some(SetUp::Ready)
            })
            .await;
            let is_done = self.heeds(n, &app).await;
            self.both[n].app = Some(app);
            if is_done {
                return;
            }
        }
        panic!("{} is never ready", self.both[n].name);
    }

    /// The user does what the app wants of them. Answers whether that was
    /// nothing.
    async fn heeds(&mut self, n: usize, app: &App) -> bool {
        self.within("what the server has", HOUR, async |walk| {
            let now = walk.security(app).await;
            now.is_key_identity || now.recovery.is_some()
        })
        .await;
        let security = self.security(app).await;
        assert_eq!(security.encryption, Encryption::Ready);
        for concern in security.concerns {
            self.counts(format!("{concern:?}"));
            let is_expected = matches!(concern, Concern::KeyReplaced | Concern::IdentityRebuilt);
            assert!(is_expected, "{concern:?}");
            app.online.was_read(concern).await.unwrap();
        }
        let name = self.both[n].name;
        let public_key = async || {
            StoredKey::read(&app.phone.edge.secrets)
                .await
                .unwrap()
                .map(|key| key.public_key())
        };
        match security.key_replacement {
            Replacement::None => {}
            Replacement::Prepared { .. } if self.below(2) == 0 => {
                self.note(format!("{name} does not want the new key"));
                app.online.discard_new_key().await.unwrap();
                return false;
            }
            Replacement::Prepared { backed_up } => {
                self.note(format!("{name} goes on with the new key"));
                if !backed_up {
                    let mut written = None;
                    app.writes_down(&mut written).await;
                    self.has_written_down(n, written);
                }
                app.replaces().await.unwrap();
                return false;
            }
            Replacement::UnderWay => return false,
        }
        let next = self.both[n].next_password();
        match &mut self.both[n].is {
            Is::Key { words } => {
                let here = public_key().await;
                words.retain(|words| Some(typed(words).public_key()) == here);
                assert_eq!(words.len(), 1, "the user does not have the words of the key");
                true
            }
            Is::Regular { passwords, .. } => {
                if security.recovery == Some(Recovery::Password) {
                    return true;
                }
                assert_eq!(security.recovery, Some(Recovery::Missing));
                app.online.set_recovery(&next).await.unwrap();
                *passwords = vec![next];
                self.note(format!("{name} sets a password"));
                false
            }
        }
    }

    // -----------------------------------------------------------------------
    // What they do

    async fn writes(&mut self, n: usize) {
        let person = &mut self.both[n];
        let Some(app) = &person.app else {
            return;
        };
        person.count += 1;
        let text = format!("{} {}", person.name, person.count);
        let content = json!({ "msgtype": "m.text", "body": text });
        let content = content.as_object().unwrap().clone();
        let chat = &self.chat;
        let sent = app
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
        for person in &mut self.both {
            if let Some(app) = person.app.take() {
                person.looks(&app, &self.chat).await;
                person.app = Some(app);
            }
        }
    }

    /// The user opens the chat, and says that they know the other one when the
    /// app asks that. Gives what the chat warns of before that.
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
        let check = match modules.identity.check_contact(&peer).await {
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
        let verdict = check.verdict();
        let asks = check.action(registration) == ContactAction::Ask && verdict != IdentityVerdict::Unbound;
        let is_known = check.master_key.is_some() && check.master_key == person.knows;
        if asks {
            let confirmed = modules.identity.confirm_contact(&peer, &check.shown().unwrap()).await;
            confirmed.unwrap();
        }
        let says = match (asks, is_known) {
            (false, _) => "waits",
            (true, true) => "confirms once more",
            (true, false) => "confirms",
        };
        self.note(format!(
            "{name} sees {:?}, {verdict:?}, {registered:?}: {says}",
            view.alerts
        ));
        for alert in &view.alerts {
            self.counts(format!("{alert:?}: {says}"));
        }
        if asks {
            let person = &mut self.both[n];
            let may_ask_again = mem::take(&mut person.may_ask_again);
            assert!(!is_known || may_ask_again, "{name} is asked for nothing");
            person.knows = check.master_key.clone();
        }
        view.alerts
    }

    /// The account goes on on another phone, with what the server has: on an
    /// earlier one, or on one with nothing on it. The last one may be broken.
    async fn takes_another_phone(&mut self, n: usize, phone: Phone) {
        let is_broken = self.below(4) == 0;
        let trouble = self.some_trouble();
        let name = self.both[n].name;
        self.note(format!("  broken: {is_broken}, {trouble:?}"));
        if is_broken {
            self.closes(n).await;
            self.both[n].phone = None;
        }
        let new = opens_on(self.world, phone).await;
        let new = self.brings_it_to(n, new, trouble).await;
        if let Some(old) = self.both[n].app.replace(new) {
            // It hears of that, unless it has no network.
            self.passes(MINUTE * 2).await;
            let chat = self.chat.clone();
            self.both[n].looks(&old, &chat).await;
            if old.host.network().borrow().is_online() {
                assert_eq!(stands(&old.account).0, Phase::ReadOnly, "the phone of {name} before");
            }
            let phone = self.is_closed(old).await;
            self.both[n].earlier.push(phone);
        }
        let phone = self.both[n].phone.take();
        self.both[n].earlier.extend(phone);
    }

    async fn takes_a_new_phone(&mut self, n: usize) {
        self.note(format!("{} takes a new phone", self.both[n].name));
        self.counts("new phone");
        self.both[n].may_ask_again = self.both[n].is_renewing;
        self.takes_another_phone(n, Phone::new(self.world)).await;
    }

    async fn goes_back(&mut self, n: usize) {
        if self.both[n].earlier.is_empty() {
            return;
        }
        let which = self.below(self.both[n].earlier.len() as u64) as usize;
        self.note(format!("{} goes back to phone {which}", self.both[n].name));
        self.counts("earlier phone");
        let phone = self.both[n].earlier.remove(which);
        self.both[n].may_ask_again = true;
        self.takes_another_phone(n, phone).await;
    }

    /// What `went` says becomes of the app of `n`.
    async fn has_gone(&mut self, n: usize, what: &str, went: &Went) {
        let name = self.both[n].name;
        match went {
            Some(Ok(())) => {
                self.note(format!("{name} {what}"));
                self.counts(what);
            }
            Some(Err(error)) => {
                self.note(format!("{name} {what}: fails, {error:?}"));
                self.counts(format!("{what}: fails"));
            }
            None => {
                self.closes(n).await;
                self.note(format!("{name} {what}: the app is closed"));
                self.counts(format!("{what}: closed"));
            }
        }
    }

    /// The user starts over with another encryption identity.
    async fn starts_over(&mut self, n: usize) {
        self.is_ready(n).await;
        self.both[n].is_renewing = true;
        let mut trouble = self.some_trouble();
        self.note(format!("  {trouble:?}"));
        let again = self.below(2) == 0;
        let before = self.both[n].app().holds().await;
        let next = self.both[n].next_password();
        let person = &mut self.both[n];
        let secret = match &mut person.is {
            Is::Regular { mail, passwords } => {
                passwords.insert(0, next.clone());
                Some((*mail, next))
            }
            Is::Key { .. } => None,
        };
        let (app, world) = (self.both[n].app(), self.world);
        let starts = async {
            let typed = secret.as_ref().map(|(_, password)| &**password);
            let Some(reauth) = app.online.reset_identity(&app.logins(), typed).await? else {
                return Ok(());
            };
            world.clock.advance(MINUTE);
            reauth.send_code().await?;
            let (mail, _) = secret.as_ref().expect("a key signs for it");
            let code = world.server.last_code(&CodeAddress::Email((*mail).to_owned())).unwrap();
            match reauth.verify_code(&code, None).await {
                Err(error) if again && error.kind.is_retryable() => {
                    world.clock.sleep(SECOND * 30).await;
                    reauth.verify_code(&code, None).await.map(drop)
                }
                done => done.map(drop),
            }
        };
        let went = self.tries(app, &mut trouble, starts).await;
        if matches!(went, Some(Ok(()))) {
            assert_ne!(app.holds().await, before);
            if let Is::Regular { passwords, .. } = &mut self.both[n].is {
                passwords.truncate(1);
            }
        }
        self.has_gone(n, "starts over", &went).await;
    }

    async fn replaces_the_key(&mut self, n: usize) {
        if let Is::Regular { .. } = self.both[n].is {
            return;
        }
        self.is_ready(n).await;
        self.both[n].is_renewing = true;
        let (mut trouble, is_early) = (self.some_trouble(), self.below(3) == 0);
        self.note(format!("  {trouble:?}, early: {is_early}"));
        let app = self.both[n].app.take().expect("an app that is open");
        let (mut early, mut written) = (trouble.take_if(|_| is_early), None);
        let prepares = async { Ok(app.writes_down(&mut written).await) };
        let is_prepared = self.tries(&app, &mut early, prepares).await.is_some();
        self.has_written_down(n, written);
        let went = match is_prepared {
            true => self.tries(&app, &mut trouble, app.replaces()).await,
            false => None,
        };
        self.both[n].app = Some(app);
        self.has_gone(n, "replaces the key", &went).await;
    }

    /// The words of a new key, when the user has got so far. They may have
    /// written them down before.
    fn has_written_down(&mut self, n: usize, written: Option<String>) {
        if let Is::Key { words } = &mut self.both[n].is {
            words.retain(|before| Some(before) != written.as_ref());
            words.splice(..0, written);
        }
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
            let held = self.both[n].app().holds().await;
            self.note(format!("  own: {held:?}, {:?}", self.both[n].app().login().device_id));
            let devices = modules.login.device.matrix.devices(&peer).await.unwrap();
            self.note(format!("  devices of the other: {devices:?}"));
        }
    }

    async fn step(&mut self) {
        let n = self.below(2) as usize;
        let name = self.both[n].name;
        let is_open = self.both[n].app.is_some();
        match self.below(26) {
            0..=7 => self.writes(n).await,
            8 if is_open => {
                self.note(format!("{name} closes the app"));
                self.closes(n).await;
            }
            8 | 9 => {
                self.note(format!("{name} opens the app"));
                self.opens(n).await;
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
            24 | 25 => {
                let after = self.some_turns();
                self.note(format!("{name} opens the app, and closes it {after} turns later"));
                self.opens(n).await;
                turns(after).await;
                self.closes(n).await;
            }
            _ => {}
        }
        if self.below(3) != 0 {
            self.passes(TENTH * self.below(20) as u32).await;
        }
        self.looks().await;
    }

    /// Whatever came before, the two can talk to each other.
    async fn is_right(&mut self) {
        self.note("is it right?");
        for n in 0..2 {
            self.is_ready(n).await;
        }
        self.passes(MINUTE * 2).await;
        for is_last in [false, false, true] {
            for n in 0..2 {
                let alerts = self.answers(n).await;
                // The other one may have needed too long for the new identity,
                // and this phone has only heard now that it is there.
                let is_refused = alerts.contains(&ChatAlert::IdentityRefused);
                assert!(!is_refused || !is_last, "{alerts:?}");
            }
            self.passes(SECOND * 5).await;
        }
        for n in 0..2 {
            self.writes(n).await;
            let (writer, text) = (&self.both[n], self.both[n].count);
            let text = format!("{} {text}", writer.name);
            // The user may have to say first that they know the other one.
            for _ in 0..20 {
                self.answers(1 - n).await;
                self.looks().await;
                if self.both[1 - n].read.contains(&text) {
                    break;
                }
                self.passes(MINUTE * 10).await;
            }
            if !self.both[1 - n].read.contains(&text) {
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
            let never: Vec<_> = writer
                .wrote
                .iter()
                .filter(|text| !reader.read.contains(*text))
                .collect();
            if !never.is_empty() {
                let never = format!("{never:?} never came");
                self.tells_all().await;
                panic!("{never}");
            }
            let shown = writer.shown(&self.chat).await.expect("the chat");
            assert_eq!((shown.state, &*shown.alerts), (ChatState::Active, &[][..]));
            let (known, held) = (&writer.knows, reader.app().holds().await);
            assert_eq!(known.as_ref(), Some(&held), "{} was not asked", writer.name);
        }
        for person in &mut self.both {
            person.is_renewing = false;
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
        if n.is_multiple_of(5) {
            walk.is_right().await;
        }
    }
    walk.is_right().await;
    mem::take(&mut walk.did)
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
