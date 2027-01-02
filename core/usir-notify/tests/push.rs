// SPDX-License-Identifier: AGPL-3.0-only

//! Registering for push, on the fake homeserver.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::executor::{LocalPool, block_on};
use futures::task::LocalSpawnExt;
use serde_json::Value;
use tempfile::TempDir;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::watch;
use usir_core::account::{Account, LoginIdentity, Parts, Phase};
use usir_notify::push::{Gateway, PushState, PushTarget, PushWay, Registration, keep, pusher};
use usir_notify::webpush::PushKeys;
use usir_testkit::clock::{ManualClock, PhoneClock};
use usir_testkit::matrix::conformance::{MatrixHarness, TestAccount};
use usir_testkit::matrix::{FakeDevices, FakeMatrix, FakeMatrixHarness};
use usir_testkit::platform::{ManualConnectivity, MemorySecretStore, SeededRng};
use usir_testkit::server_api::{FakeServer, FakeServers};
use usir_types::constants::{APP_ID, PUSH_GATEWAY_URL};
use usir_types::error::codes::{INVALID_INPUT, M_UNKNOWN_TOKEN};
use usir_types::matrix::{Device, Devices};
use usir_types::push::{Pusher, codes};
use usir_types::server_api::ServerAddress;
use usir_types::{ErrorKind, NetworkState, Pushers, Result, SecretBytes, SecretStore, UsirError};

const GOOGLE: &str = "https://fcm.googleapis.com/fcm/send/token:part";
const MOZILLA: &str = "https://updates.push.services.mozilla.com/wpush/v2/gAAAAABnExampleOfAnEndpoint";
const NTFY: &str = "https://ntfy.sh/upExample?up=1";

fn apple(token: &[u8], sandbox: bool) -> PushTarget {
    PushTarget::Apple {
        token: token.to_vec(),
        sandbox,
    }
}

fn web_push(endpoint: &str) -> PushTarget {
    PushTarget::WebPush {
        endpoint: endpoint.to_owned(),
    }
}

/// The secrets of a phone that has the keys of the example in RFC 8291, with
/// another authentication secret.
fn known_keys() -> MemorySecretStore {
    let private = URL_SAFE_NO_PAD.decode("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94");
    let auth = Vec::from_iter(0..16);
    let secret = [private.expect("base64url"), auth, b"PHONE".to_vec()].concat();
    let secrets = MemorySecretStore::new();
    block_on(secrets.put("push.keys", SecretBytes::new(secret))).expect("in memory");
    secrets
}

const KNOWN_PUBLIC_KEY: &str =
    "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";

/// The examples in the contract: web push, Apple. The gateway in them is made up.
fn examples() -> [Value; 2] {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/events/push/pusher-data.schema.json");
    let schema: Value = serde_json::from_slice(&std::fs::read(path).expect("the contract")).expect("JSON");
    let mut examples: [Value; 2] = serde_json::from_value(schema["examples"].clone()).expect("two examples");
    for example in &mut examples {
        *example.get_mut("url").expect("a gateway") = PUSH_GATEWAY_URL.into();
    }
    examples
}

#[test]
fn registrations_are_as_agreed() {
    let token = [0xfb; 32];
    // In the alphabet with `+` and `/`.
    let encoded = "+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/s=";
    let [web, of_apple] = examples();
    let mut at_google = web.clone();
    at_google["endpoint"] = GOOGLE.into();
    let (gateway, device, secrets) = (Gateway::default(), "PHONE".into(), known_keys());
    for (target, app, pushkey, data) in [
        (web_push(MOZILLA), "unifiedpush", KNOWN_PUBLIC_KEY, &web),
        (web_push(GOOGLE), "android", KNOWN_PUBLIC_KEY, &at_google),
        (apple(&token, false), "ios", encoded, &of_apple),
        (apple(&token, true), "ios.sandbox", encoded, &of_apple),
    ] {
        let made = block_on(pusher(&gateway, &device, &target, &secrets)).expect("a registration");
        assert_eq!(made.app_id, format!("{APP_ID}.{app}"));
        assert_eq!(made.pushkey, pushkey);
        assert_eq!(Value::Object(made.data), *data);
        assert_eq!(made.profile_tag.as_deref(), Some("PHONE"));
    }
}

#[test]
fn the_way_depends_on_the_push_service() {
    let way = |target| Gateway::default().way(&target).expect("a known push service");
    assert_eq!(way(apple(b"token", false)), PushWay::Apple);
    assert_eq!(way(web_push(GOOGLE)), PushWay::Google);
    for ntfy in [NTFY, "https://NTFY.sh/up"] {
        let service = "ntfy.sh".to_owned();
        assert_eq!(way(web_push(ntfy)), PushWay::UnifiedPush { service });
    }
}

#[test]
fn nothing_is_registered_that_the_gateway_drops() {
    for other in [
        "https://push.example/secret",
        "https://ntfy.sh.example/secret",
        "https://ntfy.sh:8443/secret",
        "https://someone@ntfy.sh/secret",
        "https:///secret",
    ] {
        let err = Gateway::default().way(&web_push(other)).expect_err(other);
        assert_eq!(
            (err.kind, &*err.code),
            (ErrorKind::Unsupported, codes::SERVICE_NOT_SUPPORTED)
        );
        assert!(!err.to_string().contains("secret"), "{err}");
    }
}

#[test]
fn malformed_targets_are_refused() {
    for target in [
        web_push("http://ntfy.sh/up"),
        web_push(&format!("https://ntfy.sh/{}", "u".repeat(2048 - 15))),
        apple(&[], false),
        // 516 characters.
        apple(&[7; 385], false),
    ] {
        let refused = Gateway::default().way(&target).expect_err("refused");
        assert_eq!(refused.code, INVALID_INPUT, "{target:?}");
    }
}

#[test]
fn debug_hides_where_the_phone_is_reached() {
    let shown = format!("{:?} {:?}", apple(b"secret", false), web_push("https://ntfy.sh/secret"));
    assert_eq!(shown, "Apple WebPush");
}

#[test]
fn a_device_has_one_registration() {
    async fn registered(account: &TestAccount) -> Vec<Pusher> {
        account.pushers.pushers().await.expect("list the registrations")
    }
    block_on(async {
        let harness = FakeMatrixHarness::new();
        let phone = harness.new_account().await;
        let tablet = harness.new_device(&phone).await;
        let (gateway, secrets) = (Gateway::default(), MemorySecretStore::new());
        let on = async |account: &TestAccount, target| {
            let made = pusher(&gateway, &account.device_id(), &target, &secrets).await;
            made.expect("a registration")
        };

        let of_tablet = on(&tablet, apple(b"tablet", false)).await;
        keep(&*tablet.pushers, &tablet.device_id(), Some(&of_tablet))
            .await
            .unwrap();
        // The user has another app, too.
        let foreign = Pusher {
            app_id: "org.example".to_owned(),
            profile_tag: None,
            ..of_tablet.clone()
        };
        phone.pushers.set_pusher(&foreign).await.unwrap();

        // The token changes, then the push service, then the address there.
        for target in [
            apple(b"first", false),
            apple(b"second", false),
            web_push(GOOGLE),
            web_push(NTFY),
            web_push(MOZILLA),
        ] {
            let mine = on(&phone, target).await;
            keep(&*phone.pushers, &phone.device_id(), Some(&mine)).await.unwrap();
            assert_eq!(registered(&phone).await, [of_tablet.clone(), foreign.clone(), mine]);
        }
        keep(&*phone.pushers, &phone.device_id(), None).await.unwrap();
        assert_eq!(registered(&phone).await, [of_tablet, foreign]);
    });
}

/// The devices of a phone, with a way to the server that can fail for what is
/// about push.
#[derive(Default)]
struct Connection {
    /// What every request fails with, if anything.
    failure: Mutex<Option<UsirError>>,
    asked: Mutex<u32>,
}

impl Connection {
    fn pass(&self) -> Result<()> {
        *self.asked.lock().unwrap() += 1;
        self.failure.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

struct Behind<T> {
    connection: Arc<Connection>,
    real: T,
}

#[async_trait]
impl Devices for Behind<FakeDevices> {
    async fn open(&self, homeserver_url: &str, store_dir: &Path, store_key: &[u8; 32]) -> Result<Device> {
        let device = self.real.open(homeserver_url, store_dir, store_key).await?;
        let pushers = Behind {
            connection: self.connection.clone(),
            real: device.pushers,
        };
        Ok(Device {
            pushers: Arc::new(pushers),
            ..device
        })
    }

    async fn mend(&self, store_dir: &Path) -> Result<()> {
        self.real.mend(store_dir).await
    }
}

#[async_trait]
impl Pushers for Behind<Arc<dyn Pushers>> {
    async fn pushers(&self) -> Result<Vec<Pusher>> {
        self.connection.pass()?;
        self.real.pushers().await
    }

    async fn set_pusher(&self, pusher: &Pusher) -> Result<()> {
        self.connection.pass()?;
        self.real.set_pusher(pusher).await
    }

    async fn remove_pusher(&self, app_id: &str, pushkey: &str) -> Result<()> {
        self.connection.pass()?;
        self.real.remove_pusher(app_id, pushkey).await
    }
}

const SERVER: &str = "fake.usir.test";
const ALICE: &str = "@alice:fake.usir.test";

/// The app of a phone while it runs, with its registration. Nobody is logged
/// in at first.
struct App {
    matrix: FakeMatrix,
    server: FakeServer,
    clock: ManualClock,
    /// What the phone shows, for the registration.
    shown: PhoneClock,
    network: ManualConnectivity,
    connection: Arc<Connection>,
    secrets: Arc<MemorySecretStore>,
    account: Account,
    registration: Option<Registration>,
    states: watch::Receiver<PushState>,
    ended: Arc<Mutex<bool>>,
    /// Runs the registration, and only when [`App::settle`] says so.
    pool: LocalPool,
    /// Runs what the account does.
    runtime: Runtime,
    _dir: TempDir,
}

impl App {
    fn start() -> Self {
        let clock = ManualClock::default();
        let matrix = FakeMatrix::with_clock(SERVER, Arc::new(clock.clone()));
        let server = FakeServer::new(&matrix);
        let servers = FakeServers::new();
        servers.add(&server);
        let connection = Arc::new(Connection::default());
        let devices = Behind {
            connection: connection.clone(),
            real: FakeDevices::new(),
        };
        devices.real.add(&matrix);
        let secrets = Arc::new(MemorySecretStore::new());
        let dir = tempfile::tempdir().expect("a directory");
        let runtime = Builder::new_multi_thread().worker_threads(1).build().unwrap();
        let parts = Parts {
            data_dir: dir.path().to_owned(),
            servers: Arc::new(servers),
            devices: Arc::new(devices),
            secrets: secrets.clone(),
            clock: Arc::new(clock.clone()),
            rng: Arc::new(SeededRng::new(1)),
        };
        let account = runtime.block_on(Account::open(parts)).unwrap();

        let network = ManualConnectivity::default();
        let shown = PhoneClock::new(Arc::new(clock.clone()));
        let (registration, work) = Registration::new(
            Gateway::default(),
            account.clone(),
            secrets.clone(),
            Arc::new(shown.clone()),
            &network,
        );
        let ended = Arc::<Mutex<bool>>::default();
        let end = ended.clone();
        let pool = LocalPool::new();
        let work = async move {
            work.await;
            *end.lock().unwrap() = true;
        };
        pool.spawner().spawn_local(work).unwrap();
        let mut app = Self {
            matrix,
            server,
            clock,
            shown,
            network,
            connection,
            secrets,
            account,
            states: registration.states(),
            registration: Some(registration),
            ended,
            pool,
            runtime,
            _dir: dir,
        };
        assert_eq!(app.settle(), (None, false));
        app
    }

    /// The app of somebody who is logged in.
    fn logged_in() -> Self {
        let mut app = Self::start();
        app.log_in();
        assert_eq!(app.settle(), (None, false));
        app
    }

    /// Until the account is here for good. Right after a logout the server may
    /// still have the login before, and then that takes a moment.
    fn log_in(&self) {
        self.enter();
        let mut states = self.account.states();
        let here = states.wait_for(|state| state.phase == Phase::SignedIn);
        self.runtime.block_on(here).expect("the account is open");
    }

    fn enter(&self) {
        let server = ServerAddress {
            name: SERVER.to_owned(),
            url: format!("https://{SERVER}"),
        };
        let identity = LoginIdentity::Email {
            address: "alice@mail.test".to_owned(),
        };
        let granted = self.server.let_in(&ALICE.into());
        let entered = self.account.enter(&server, &granted, &identity);
        self.runtime.block_on(entered).expect("log in");
    }

    fn log_out(&self) {
        self.runtime.block_on(self.account.log_out(false)).expect("log out");
    }

    fn set_target(&self, target: Option<PushTarget>) {
        self.registration.as_ref().unwrap().set_target(target).unwrap();
    }

    /// Lets the registration do what it can do now. Returns its state then.
    fn settle(&mut self) -> (Option<PushWay>, bool) {
        self.pool.run_until_stalled();
        self.state()
    }

    fn state(&mut self) -> (Option<PushWay>, bool) {
        let state = self.states.borrow_and_update();
        (state.way.clone(), state.registered)
    }

    fn fail(&self, failure: Option<UsirError>) {
        *self.connection.failure.lock().unwrap() = failure;
    }

    fn asked(&self) -> u32 {
        *self.connection.asked.lock().unwrap()
    }

    fn pass(&mut self, seconds: u64) {
        self.clock.advance(Duration::from_secs(seconds));
        self.pool.run_until_stalled();
    }

    fn registered(&self) -> Vec<Pusher> {
        self.matrix.pushers_of(&ALICE.into())
    }

    fn has_keys(&self) -> bool {
        block_on(PushKeys::find(&*self.secrets)).expect("in memory").is_some()
    }
}

const TO_APPLE: (Option<PushWay>, bool) = (Some(PushWay::Apple), false);
const BY_APPLE: (Option<PushWay>, bool) = (Some(PushWay::Apple), true);

#[test]
fn the_server_is_told_until_it_knows() {
    let mut app = App::logged_in();
    app.fail(Some(UsirError::network("no answer")));
    app.set_target(Some(apple(b"token", false)));
    assert_eq!(app.state(), TO_APPLE, "before the server is asked");
    assert_eq!(app.settle(), TO_APPLE);
    assert_eq!(app.asked(), 1);

    app.pass(14);
    assert_eq!(app.asked(), 1);
    app.pass(1);
    assert_eq!(app.asked(), 2);
    app.pass(29);
    assert_eq!(app.asked(), 2);
    app.fail(None);
    app.pass(1);
    assert_eq!(app.settle(), BY_APPLE);
    assert_eq!(app.registered().len(), 1);

    app.set_target(None);
    assert_eq!(app.settle(), (None, false));
    assert_eq!(app.registered(), []);
}

#[test]
fn servers_that_ask_for_time_get_it() {
    let mut app = App::logged_in();
    app.fail(Some(
        UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "slow down").with_retry_after_ms(60_000),
    ));
    app.set_target(Some(apple(b"token", false)));
    app.settle();
    app.pass(59);
    assert_eq!(app.asked(), 1);
    app.pass(1);
    assert_eq!(app.asked(), 2);
}

#[test]
fn a_network_that_comes_back_ends_the_wait() {
    let mut app = App::logged_in();
    app.network.set(NetworkState::Offline);
    app.fail(Some(UsirError::network("offline")));
    app.set_target(Some(apple(b"token", false)));
    assert_eq!(app.settle(), TO_APPLE);
    app.fail(None);
    app.network.set(NetworkState::Cellular);
    assert_eq!(app.settle(), BY_APPLE);
    let asked = app.asked();
    app.network.set(NetworkState::Wifi);
    app.settle();
    assert_eq!(app.asked(), asked, "nothing is left to do");
}

#[test]
fn registrations_that_went_missing_come_back() {
    let mut app = App::logged_in();
    app.set_target(Some(apple(b"token", false)));
    assert_eq!(app.settle(), BY_APPLE);
    let lose = |app: &App| {
        let login = app.account.state().login.unwrap();
        block_on(keep(&*login.device.pushers, &login.device_id, None)).unwrap();
        assert_eq!(app.registered(), []);
    };

    lose(&app);
    app.pass(24 * 3600 - 1);
    assert_eq!(app.registered(), []);
    app.pass(1);
    assert_eq!(app.registered().len(), 1);

    lose(&app);
    app.set_target(Some(apple(b"token", false)));
    app.pool.run_until_stalled();
    assert_eq!(app.registered().len(), 1);
    assert!(!app.states.has_changed().unwrap(), "it is the same all along");

    // Also when the user sets the clock right meanwhile.
    app.shown.set_ahead(24 * 60);
    app.set_target(Some(apple(b"token", false)));
    app.pool.run_until_stalled();
    lose(&app);
    app.shown.set_ahead(0);
    app.network.set(NetworkState::Cellular);
    app.pool.run_until_stalled();
    app.pass(24 * 3600);
    assert_eq!(app.registered().len(), 1);
}

#[test]
fn nothing_changes_before_the_app_has_said_where_to() {
    let mut app = App::logged_in();
    app.pass(48 * 3600);
    app.network.set(NetworkState::Offline);
    app.network.set(NetworkState::Wifi);
    app.settle();
    assert_eq!(app.asked(), 0);
}

#[test]
fn whoever_is_logged_in_is_registered() {
    let mut app = App::start();
    let to = Some(PushWay::Google);
    app.set_target(Some(web_push(GOOGLE)));
    assert_eq!(app.settle(), (to.clone(), false));
    app.pass(48 * 3600);
    assert_eq!((app.asked(), app.has_keys()), (0, false));

    app.log_in();
    assert_eq!(app.settle(), (to.clone(), true));
    let first = app.registered();

    app.log_out();
    assert_eq!(app.settle(), (to.clone(), false));
    assert_eq!(app.registered(), []);
    assert!(!app.has_keys());

    // The same account again, or another one: nobody can tell.
    app.log_in();
    assert_eq!(app.settle(), (to.clone(), true));
    let second = app.registered();
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_ne!(first[0].pushkey, second[0].pushkey);
    assert_ne!(first[0].data["auth"], second[0].data["auth"]);

    // Too fast for anybody to see.
    app.log_out();
    app.fail(Some(UsirError::network("no answer")));
    app.log_in();
    assert_eq!(app.settle(), (to.clone(), false));
    app.fail(None);
    app.pass(15);
    assert_eq!(app.settle(), (to, true));
    assert_ne!(app.registered()[0].pushkey, second[0].pushkey);
}

#[test]
fn an_account_on_another_phone_stays_there_until_it_has_moved() {
    let mut app = App::start();
    app.set_target(Some(apple(b"token", false)));
    // The other phone.
    block_on(app.matrix.logged_in_client("alice"));
    app.enter();
    assert_eq!(app.account.state().phase, Phase::TakeoverPending);
    assert_eq!(app.settle(), TO_APPLE);
    assert_eq!(app.asked(), 0);
    app.runtime.block_on(app.account.complete_takeover()).unwrap();
    assert_eq!(app.settle(), BY_APPLE);
}

#[test]
fn a_login_that_is_over_is_reported() {
    let mut app = App::logged_in();
    app.set_target(Some(web_push(GOOGLE)));
    app.settle();
    assert!(app.has_keys());
    app.fail(Some(UsirError::new(
        ErrorKind::Unauthorized,
        M_UNKNOWN_TOKEN,
        "logged out",
    )));
    app.set_target(Some(web_push(GOOGLE)));
    // The account changes on a thread of its own.
    let mut states = app.states.clone();
    app.pool.run_until(states.wait_for(|state| !state.registered)).unwrap();
    assert_eq!(app.account.state().phase, Phase::ReadOnly);
    let asked = app.asked();
    app.pass(3600);
    assert_eq!(app.settle(), (Some(PushWay::Google), false));
    assert_eq!((app.asked(), app.has_keys()), (asked, false));
}

#[test]
fn the_work_ends_with_the_app() {
    let mut app = App::logged_in();
    app.set_target(Some(apple(b"token", false)));
    app.settle();
    app.registration = None;
    app.settle();
    assert!(*app.ended.lock().unwrap());
}
