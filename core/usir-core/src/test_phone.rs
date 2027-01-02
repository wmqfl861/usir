// SPDX-License-Identifier: AGPL-3.0-only

//! For tests: a server that phones can log in to, and phones that are closed
//! and opened again, lose their data, and fail or stop at any step.

use std::fs::{self, File};
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::Notify;
use usir_security::canonical_json;
use usir_security::declaration::rotation_statement;
use usir_security::links::{Link, OidcCallback, Site};
use usir_security::mnemonic::{self, Language};
use usir_security::own_chain::{IDENTITY_CHAIN_SECRET, verify_own_chain};
use usir_security::seed::IdentitySeed;
use usir_security::stored_key::{self, StoredKey};
use usir_security::{account_id, b64};
use usir_testkit::clock::ManualClock;
use usir_testkit::matrix::{FakeDevices, FakeMatrix};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_testkit::server_api::{FakeServer, FakeServers, solve};
use usir_types::archive::Mutation;
use usir_types::crypto::{ReauthCredential, RecoveryPassphrase, RecoverySecret};
use usir_types::identity::IdentityPublicKey;
use usir_types::matrix::{Device, Devices};
use usir_types::server_api::{CodeAddress, FoundServer, LoginMethod, LoginResult, LoginService, ServerAddress};
use usir_types::{
    Archive, Clock, CryptoGateway, DeviceId, ErrorKind, MatrixGateway, Result, SecretAccess, SecretBytes, SecretStore,
    ServerApi, Servers, UserId, UsirError,
};

use crate::SystemClock;
use crate::account::{Account, Login, LoginIdentity, Parts, Phase, Reason};
use crate::login::{Logins, ServicePrompt};
use crate::reauth::Reauth;

pub(crate) const NAME: &str = "fake.usir.test";
pub(crate) const ALICE: &str = "alice@mail.test";
pub(crate) const BOB: &str = "bob@mail.test";

/// A server that phones can log in to.
#[derive(Clone)]
pub(crate) struct World {
    pub(crate) clock: ManualClock,
    pub(crate) server: FakeServer,
    pub(crate) servers: FakeServers,
    pub(crate) devices: FakeDevices,
}

impl World {
    pub(crate) fn new() -> Self {
        let clock = ManualClock::default();
        let matrix = FakeMatrix::with_clock(NAME, Arc::new(clock.clone()));
        let world = Self {
            clock,
            server: FakeServer::new(&matrix),
            servers: FakeServers::new(),
            devices: FakeDevices::new(),
        };
        world.servers.add(&world.server);
        world.devices.add(&matrix);
        world
    }

    pub(crate) fn address(&self) -> ServerAddress {
        ServerAddress {
            name: NAME.to_owned(),
            url: format!("https://{NAME}"),
        }
    }

    /// The server lets the owner of `email` in, who has not used that yet.
    pub(crate) async fn grant(&self, email: &str) -> LoginResult {
        // One code a minute.
        self.clock.advance(Duration::from_secs(60));
        let api = self.server.api(None);
        let to = CodeAddress::Email(email.to_owned());
        let challenge = api.challenge(LoginMethod::Email).await.unwrap();
        let sent = api.send_code(&to, &solve(&challenge), None).await.unwrap();
        let code = self.server.last_code(&to).unwrap();
        api.verify_code(&sent.session, &code, None).await.unwrap()
    }

    /// The server lets the key identity of [`Phone::put_key`] in.
    pub(crate) fn grant_key(&self) -> LoginResult {
        self.server.let_in(&key_identity(KEY))
    }

    /// The owner of [`KEY`] has replaced it with [`NEW_KEY`], on a phone that
    /// is logged out by now. The server has what says so.
    pub(crate) async fn replace_key(&self) -> UserId {
        let [old, new] = [KEY, NEW_KEY].map(|seed| IdentitySeed::from_bytes(seed).identity_key());
        let public_key = |key: &[u8; 32]| IdentityPublicKey::new(b64::encode(key));
        let keys = [old.public_key(), new.public_key()];
        let user = self.server.add_key_account(&keys.each_ref().map(public_key));
        let statement = rotation_statement(&old, &keys[1], self.clock.now()).unwrap();
        let chain = canonical_json::Value::Array(vec![statement]);
        let chain = verify_own_chain(&chain, user.as_str(), &keys[1]).unwrap();
        let chain = SecretBytes::new(chain.to_secret().unwrap().into_bytes());

        let matrix = self.server.matrix();
        let client = matrix.logged_in_client(user.localpart().unwrap()).await;
        let passphrase = IdentitySeed::from_bytes(NEW_KEY).recovery_passphrase();
        let opens = RecoverySecret::Passphrase(RecoveryPassphrase::new(passphrase.to_string()).unwrap());
        client.create_default_recovery_key(&opens).await.unwrap();
        client.set_secret(&opens, IDENTITY_CHAIN_SECRET, &chain).await.unwrap();
        client.log_out().await.unwrap();
        user
    }

    /// Logs the phone of `account` in as the owner of `email`.
    pub(crate) async fn log_in(&self, account: &Account, email: &str) -> Result<()> {
        let granted = self.grant(email).await;
        account.enter(&self.address(), &granted, &by_mail(email)).await
    }
}

pub(crate) fn by_mail(email: &str) -> LoginIdentity {
    LoginIdentity::Email {
        address: email.to_owned(),
    }
}

/// The seed of a key identity.
pub(crate) const KEY: [u8; 16] = [7; 16];
/// The one with which its owner replaces it ([`World::replace_key`]).
pub(crate) const NEW_KEY: [u8; 16] = [8; 16];

/// Where its key is in the secure storage, all but the seed.
pub(crate) const KEY_NAME: &str = "identity.key";
/// Where the seed is, which only an unlocked phone reads.
pub(crate) const SEED_NAME: &str = "identity.seed";

/// The account of the key identity with that seed.
pub(crate) fn key_identity(seed: [u8; 16]) -> UserId {
    let key = IdentitySeed::from_bytes(seed).identity_key().public_key();
    UserId::new(account_id::user_id(&account_id::key_localpart(&key), NAME).unwrap())
}

/// The key with the seed `seed`, as its owner has it from their 12 words.
pub(crate) fn from_words(seed: [u8; 16]) -> StoredKey {
    let words = mnemonic::to_text(&IdentitySeed::from_bytes(seed), Language::English);
    StoredKey::from_mnemonic(&words, NAME).unwrap()
}

/// What a test makes of a step that the phone takes: before and after each
/// one it can look at the phone and change something.
type Hook = Box<dyn FnMut(&str) -> Then + Send>;

pub(crate) enum Then {
    GoOn,
    /// Once the test says so.
    Wait(Arc<Notify>),
    Fail,
    FailWith(UsirError),
    /// The power is cut: nothing comes after this.
    Stop,
}

/// The secure storage, the devices and the servers of a phone.
pub(crate) struct Edge {
    world: World,
    pub(crate) secrets: MemorySecretStore,
    hook: Mutex<Option<Hook>>,
}

impl Edge {
    fn look(&self, step: &str) -> Then {
        match &mut *self.hook.lock().unwrap() {
            Some(hook) => hook(step),
            None => Then::GoOn,
        }
    }

    async fn step(&self, step: &str) -> Result<()> {
        match self.look(step) {
            Then::GoOn => Ok(()),
            Then::Wait(until) => {
                until.notified().await;
                Ok(())
            }
            Then::Fail => Err(UsirError::internal("it does not work")),
            Then::FailWith(error) => Err(error),
            Then::Stop => std::future::pending().await,
        }
    }
}

#[async_trait]
impl SecretStore for Edge {
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
        self.step(&format!("get {name}")).await?;
        self.secrets.get(name).await
    }

    async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()> {
        self.step(&format!("put {name}")).await?;
        self.secrets.put_with_access(name, secret, access).await?;
        self.step(&format!("have put {name}")).await
    }

    async fn delete(&self, name: &str) -> Result<()> {
        self.step(&format!("delete {name}")).await?;
        self.secrets.delete(name).await?;
        self.step(&format!("have deleted {name}")).await
    }
}

#[async_trait]
impl Devices for Edge {
    async fn open(&self, homeserver_url: &str, store_dir: &Path, store_key: &[u8; 32]) -> Result<Device> {
        self.step("open the stores").await?;
        let device = self.world.devices.open(homeserver_url, store_dir, store_key).await?;
        self.step("have opened the stores").await?;
        Ok(device)
    }

    async fn mend(&self, store_dir: &Path) -> Result<()> {
        self.step("mend the stores").await?;
        self.world.devices.mend(store_dir).await
    }
}

#[async_trait]
impl Servers for Edge {
    async fn find(&self, name: &str) -> Result<FoundServer> {
        self.world.servers.find(name).await
    }

    /// The first thing after the device has logged in.
    fn open(&self, address: &ServerAddress, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        self.look("have logged in");
        self.world.servers.open(address, access_token)
    }
}

pub(crate) struct Phone {
    pub(crate) dir: TempDir,
    pub(crate) edge: Arc<Edge>,
}

impl Phone {
    pub(crate) fn new(world: &World) -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            edge: Arc::new(Edge {
                world: world.clone(),
                secrets: MemorySecretStore::new(),
                hook: Mutex::default(),
            }),
        }
    }

    pub(crate) async fn try_open(&self) -> Result<Account> {
        // Not the same numbers after a restart.
        let seed = self.edge.world.clock.now().as_millis() as u64 ^ self.dir.path().as_os_str().len() as u64;
        let parts = Parts {
            data_dir: self.dir.path().to_owned(),
            servers: self.edge.clone(),
            devices: self.edge.clone(),
            secrets: self.edge.clone(),
            clock: Arc::new(self.edge.world.clock.clone()),
            rng: Arc::new(SeededRng::new(seed)),
        };
        Account::open(parts).await
    }

    /// The app starts.
    pub(crate) async fn open(&self) -> Account {
        self.edge.world.clock.advance(Duration::from_millis(1));
        self.try_open().await.unwrap()
    }

    /// Where the app on it logs in to `account`.
    pub(crate) fn logins(&self, account: &Account) -> Logins {
        Logins::new(account, self.edge.clone(), Arc::new(self.edge.world.clock.clone()))
    }

    /// The app is closed, at a moment when it does nothing.
    pub(crate) async fn close(&self, account: Account) {
        let ended = account.when_ended();
        drop(account);
        eventually(ended).await;
    }

    pub(crate) fn set_hook(&self, hook: impl FnMut(&str) -> Then + Send + 'static) {
        *self.edge.hook.lock().unwrap() = Some(Box::new(hook));
    }

    /// Steps whose name begins with `step` fail from now on.
    pub(crate) fn fail_at(&self, step: &'static str) {
        self.set_hook(move |now| match now.starts_with(step) {
            true => Then::Fail,
            false => Then::GoOn,
        });
    }

    pub(crate) fn drop_hook(&self) {
        *self.edge.hook.lock().unwrap() = None;
    }

    /// The archives, the devices and the secrets on this phone.
    pub(crate) fn places(&self) -> (usize, usize, usize) {
        let count = |kind: &str| list(&self.dir.path().join(kind)).len();
        (count("archive"), count("matrix"), self.edge.secrets.names().len())
    }

    pub(crate) fn file(&self) -> PathBuf {
        self.dir.path().join("account.json")
    }

    pub(crate) fn written(&self) -> Value {
        serde_json::from_slice(&fs::read(self.file()).unwrap()).unwrap()
    }

    /// Puts the key of the key identity `seed` into the secure storage, in
    /// place of the one that is there.
    pub(crate) async fn put_key(&self, seed: [u8; 16]) {
        let secrets = &self.edge.secrets;
        stored_key::delete(secrets, None).await.unwrap();
        from_words(seed).store(secrets).await.unwrap();
        assert_eq!(self.key().await, Some(key_identity(seed)));
    }

    /// Whose key is in the secure storage.
    pub(crate) async fn key(&self) -> Option<UserId> {
        stored_key::account(&*self.edge).await.unwrap()
    }

    /// The one place of `kind`, and the name of its secret.
    pub(crate) fn place(&self, kind: &str) -> (PathBuf, String) {
        let places = list(&self.dir.path().join(kind));
        assert_eq!(places.len(), 1, "{places:?}");
        let slot = places[0].file_name().unwrap().to_str().unwrap().to_owned();
        (places[0].clone(), format!("{kind}.{slot}"))
    }

    /// A phone with everything that is on this one.
    pub(crate) async fn copy(&self) -> Self {
        let copy = Self::new(&self.edge.world);
        copy_dir(self.dir.path(), copy.dir.path());
        for name in self.edge.secrets.names() {
            let secret = self.edge.secrets.get(&name).await.unwrap().unwrap();
            let access = self.edge.secrets.access(&name).unwrap();
            copy.edge.secrets.put_with_access(&name, secret, access).await.unwrap();
        }
        copy
    }

    /// Does `change`, and cuts the power at its step number `n`: which one
    /// that is, and the phone when it has power again. `None` when `change`
    /// ends before that.
    pub(crate) async fn cut_off(
        &self,
        n: usize,
        change: impl Future<Output = Result<()>> + Send + 'static,
    ) -> Option<(String, Self)> {
        let stopped = Arc::new(Mutex::new(None));
        let (mut left, at) = (n, Arc::clone(&stopped));
        self.set_hook(move |step| {
            // Reading changes nothing.
            if step.starts_with("get ") {
                return Then::GoOn;
            }
            if left > 0 {
                left -= 1;
                return Then::GoOn;
            }
            at.lock().unwrap().get_or_insert_with(|| step.to_owned());
            Then::Stop
        });
        let change = tokio::spawn(change);
        eventually(|| change.is_finished() || stopped.lock().unwrap().is_some()).await;
        self.drop_hook();
        let step = stopped.lock().unwrap().take()?;
        Some((step, self.copy().await))
    }
}

pub(crate) fn list(dir: &Path) -> Vec<PathBuf> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
        Err(_) => Vec::new(),
    }
}

fn copy_dir(from: &Path, to: &Path) {
    for path in list(from) {
        let copy = to.join(path.file_name().unwrap());
        if path.is_dir() {
            fs::create_dir(&copy).unwrap();
            copy_dir(&path, &copy);
        } else {
            fs::copy(&path, &copy).unwrap();
        }
    }
}

impl Phone {
    /// The file of the archive. The app is closed.
    fn archive(&self) -> File {
        let path = self.place("archive").0.join("archive.db");
        File::options().read(true).write(true).open(path).unwrap()
    }

    /// How many pages it has.
    pub(crate) fn pages(&self) -> u64 {
        self.archive().metadata().unwrap().len() / PAGE
    }

    /// The storage loses the page `number` of it, counted from 1.
    pub(crate) fn lose_page(&self, number: u64) {
        let nothing = [0; PAGE as usize];
        self.archive().write_all_at(&nothing, (number - 1) * PAGE).unwrap();
    }

    /// The storage loses the first page of it that has that on it.
    pub(crate) async fn loses(&self, world: &World, what: Gone) {
        // The server is not to hear of the phones that are only to look.
        world.server.set_reachable(false);
        for page in 1.. {
            let copy = self.copy().await;
            copy.lose_page(page);
            let account = copy.open().await;
            in_time(world, account.repair_archive(|_, _| Ok(()))).await.unwrap();
            if Gone::of(&account) == what {
                self.lose_page(page);
                break;
            }
        }
        world.server.set_reachable(true);
    }
}

/// How large the pages of an archive are.
const PAGE: u64 = 4096;

/// What the user loses with a page of the archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Gone {
    Nothing,
    Messages,
    Settings,
    /// They have to log in again.
    Login,
}

impl Gone {
    /// As `account` says it after a repair.
    pub(crate) fn of(account: &Account) -> Self {
        let (goes_on, losses) = (account.state().login.is_some(), account.state().losses);
        let losses = losses.unwrap_or_default();
        match (goes_on, losses.messages, losses.settings) {
            (true, 0, false) => Self::Nothing,
            (true, 0, true) => Self::Settings,
            (true, _, false) => Self::Messages,
            (false, 0, false) => Self::Login,
            other => panic!("{other:?}"),
        }
    }
}

/// A phone that Alice is logged in on, with a code to [`ALICE`], and where the
/// app on it logs in.
pub(crate) async fn alices_phone(world: &World) -> (Phone, Account, Logins) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    world.log_in(&account, ALICE).await.unwrap();
    let logins = phone.logins(&account);
    (phone, account, logins)
}

/// The same for the key identity of [`KEY`]: the server has its account, and
/// the phone its key.
pub(crate) async fn keys_phone(world: &World) -> (Phone, Account, Logins) {
    let key = IdentitySeed::from_bytes(KEY).identity_key().public_key();
    let key = IdentityPublicKey::new(b64::encode(&key));
    assert_eq!(world.server.add_key_account(&[key]), key_identity(KEY));
    let phone = Phone::new(world);
    phone.put_key(KEY).await;
    let account = phone.open().await;
    let (server, granted) = (world.address(), world.grant_key());
    account.enter(&server, &granted, &LoginIdentity::Key).await.unwrap();
    let logins = phone.logins(&account);
    (phone, account, logins)
}

/// A phone that Alice is logged in on with her Google account.
pub(crate) async fn googles_phone(world: &World) -> (Phone, Account, Logins) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    let logins = phone.logins(&account);
    let prompt = logins.start_service_login(NAME, LoginService::Google).await.unwrap();
    let token = world.server.sign_in(LoginService::Google, ALICE, &prompt.nonce);
    logins.log_in_with_service(Some(&token), None).await.unwrap();
    (phone, account, logins)
}

/// What the app asks the page of a login service for as `name`.
pub(crate) fn asked(prompt: &ServicePrompt, name: &str) -> String {
    let page = reqwest::Url::parse(&prompt.url).unwrap();
    let mut asked = page.query_pairs();
    asked.find(|(asked, _)| asked == name).unwrap().1.into_owned()
}

/// The link with which that page sends the user back, with `answer` in it.
pub(crate) fn link_back(prompt: &ServicePrompt, answer: &str) -> OidcCallback {
    let (back, state) = (asked(prompt, "redirect_uri"), asked(prompt, "state"));
    match Site::OFFICIAL.parse(&format!("{back}#state={state}&{answer}")) {
        Ok(Link::OidcCallback(callback)) => callback,
        other => panic!("{other:?}"),
    }
}

/// `person` logs in at `service` on that page.
pub(crate) fn sign_in(world: &World, prompt: &ServicePrompt, service: LoginService, person: &str) -> OidcCallback {
    let token = world.server.sign_in(service, person, &asked(prompt, "nonce"));
    link_back(prompt, &format!("id_token={token}"))
}

/// Has a code sent to Alice for `reauth`, one minute after the last one, and
/// reads it.
pub(crate) async fn code_for(world: &World, reauth: &Reauth) -> String {
    world.clock.advance(Duration::from_secs(60));
    reauth.send_code().await.unwrap();
    let mail = CodeAddress::Email(ALICE.to_owned());
    world.server.last_code(&mail).unwrap()
}

/// Does `action`, for which time passes whenever something waits for that.
pub(crate) async fn in_time<T>(world: &World, action: impl Future<Output = T>) -> T {
    let mut action = pin!(action);
    loop {
        tokio::select! {
            biased;
            done = &mut action => return done,
            () = eventually(|| world.clock.pending_sleeps() > 0) => {
                world.clock.advance_to_next();
            }
        }
    }
}

/// A credential that no server has given.
pub(crate) fn no_credential() -> ReauthCredential {
    ReauthCredential::new("none".to_owned())
}

/// Has the server delete the account with `deletion`, without the phone
/// hearing of it: the answer to the request that comes after `answered` others
/// gets lost, and nothing reaches the server until the phone gives up.
pub(crate) async fn delete_unheard<T>(world: &World, answered: u32, deletion: impl Future<Output = Result<T>>) {
    let clock = &world.clock;
    world.server.lose_answer_after(answered);
    let mut deletion = pin!(deletion);
    let asks_again = || clock.next_deadline() == Some(clock.now().saturating_add(Duration::from_secs(1)));
    tokio::select! {
        biased;
        _ = &mut deletion => panic!("it does not ask again"),
        () = eventually(asks_again) => {}
    }
    world.server.set_reachable(false);
    let failed = in_time(world, deletion).await;
    assert_eq!(failed.err().unwrap().kind, ErrorKind::Network);
    world.server.set_reachable(true);
}

/// Waits for something that happens in the background.
#[track_caller]
pub(crate) fn eventually(so: impl Fn() -> bool) -> impl Future<Output = ()> {
    let caller = std::panic::Location::caller();
    async move {
        for _ in 0..2000 {
            if so() {
                return;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("line {} waits for something that does not happen", caller.line());
    }
}

pub(crate) fn stands(account: &Account) -> (Phase, Option<Reason>) {
    let state = account.state();
    assert_eq!(
        state.login.is_some(),
        matches!(state.phase, Phase::SignedIn | Phase::TakeoverPending)
    );
    assert_eq!(
        state.archive.is_some(),
        state.login.is_some() || state.phase == Phase::ReadOnly
    );
    (state.phase, state.reason)
}

/// Stands for the messages of the account.
pub(crate) const NOTE: &str = "privacy.note";

pub(crate) async fn take_note(account: &Account) {
    let note = Mutation::SetSetting {
        key: NOTE.to_owned(),
        value: Some(json!("hello")),
    };
    account.state().archive.unwrap().commit(vec![note]).await.unwrap();
}

pub(crate) async fn has_note(account: &Account) -> bool {
    let archive = account.state().archive.unwrap();
    archive.setting(NOTE).await.unwrap() == Some(json!("hello"))
}

/// The operator has everybody log in again, and the phone of `account` hears
/// of it. Answers which device it was.
pub(crate) async fn login_expires(world: &World, account: &Account) -> DeviceId {
    let login = account.state().login.unwrap();
    let user = login.device.matrix.session().unwrap().user_id;
    world.server.matrix().expire_logins(&user);
    let refusal = login.server.takeover().await.unwrap_err();
    account.refused(&login.device_id, &refusal).await;
    assert_eq!(stands(account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    login.device_id
}

/// The devices that this phone was before, and whether each of them can still
/// be opened. It does not need them after that.
pub(crate) async fn is_done_with_before(account: &Account) -> Vec<(DeviceId, bool)> {
    let present = account.state().login.unwrap().device_id;
    let mut before = Vec::new();
    for device in account.devices_before(&present).await.unwrap() {
        let opens = account.open_before(&device).await.unwrap().is_some();
        account.forget_before(&device).await.unwrap();
        before.push((device, opens));
    }
    assert_eq!(account.devices_before(&present).await.unwrap(), []);
    before
}

/// The devices that the server has for the account of `login`.
pub(crate) async fn devices_of(login: &Login) -> Vec<DeviceId> {
    let devices = login.device.matrix.logged_in_devices().await.unwrap();
    devices.into_iter().map(|device| device.device_id).collect()
}
