// SPDX-License-Identifier: AGPL-3.0-only

//! What the measuring app does with a server, on the local development
//! environment: `tools/dev/env.sh up`, then in `core/`
//! `cargo test --workspace --features usir-matrix/devserver --test devserver`.

use std::fmt::Write;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tempfile::TempDir;
use usir_core::account::{Account, Parts};
use usir_core::login::Logins;
use usir_core::online::Modules;
use usir_core::{Host, HttpServers, MatrixDevices, Online, OsRng};
use usir_matrix::{MatrixClient, MatrixConfig, MatrixWatch, Requests};
use usir_measure::Measurement;
use usir_measure::direct::{self, Network, Side};
use usir_measure::notices::{self, Homeserver, Method, Way};
use usir_measure::phone::{Phone, Progress};
use usir_testkit::block_on;
use usir_testkit::devlogin::{DevClock, DevServer};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::clock::timeout;
use usir_types::error::codes::M_LIMIT_EXCEEDED;
use usir_types::matrix::Session;
use usir_types::push::Watch;
use usir_types::server_api::{FoundServer, ServerAddress};
use usir_types::{Clock, LifecycleState, MatrixGateway, NetworkState, Result, SecretStore, ServerApi, Servers};

/// A new account, and where it keeps its things.
async fn log_in(server: &DevServer) -> (Session, TempDir) {
    let stores = tempfile::tempdir().expect("a directory");
    let config = MatrixConfig::new(server.homeserver_url(), stores.path());
    let client = MatrixClient::new(config, &[7; 32]).await.expect("open the client");
    let login = server.login().await.expect("a login token");
    let session = client.login_with_token(&login.login_token, &login.device_id);
    (session.await.expect("log in"), stores)
}

/// The client API for a phone that measures how notices come. What the server
/// is to send in an hour it sends in two seconds.
struct Hurried(Requests);

impl Hurried {
    fn new(server: &DevServer, session: &Session) -> Self {
        Self(Requests::new(server.homeserver_url(), Some(&session.access_token)).expect("a client"))
    }
}

#[async_trait]
impl Homeserver for Hurried {
    async fn ask(&self, method: Method, path: &[&str], query: &[(&str, &str)]) -> Result<Value> {
        let mut query = query.to_vec();
        let mut sooner = String::new();
        if let Some((_, delay)) = query.iter_mut().find(|(name, _)| name.ends_with(".delay")) {
            write!(sooner, "{}", delay.parse::<u64>().expect("milliseconds") / 1_800).expect("write");
            *delay = &sooner;
        }
        match method {
            Method::Get => self.0.get(path, &query).await,
            Method::Post(body) => self.0.post(path, &query, &body).await,
            Method::Put(body) => self.0.put(path, &query, &body).await,
        }
    }
}

/// The server keeps messages of an account that is gone from every phone, and
/// sends them on its own. The phone hears of each, and learns how late.
#[test]
fn a_phone_measures_how_late_it_hears_of_messages() {
    block_on(async {
        let server = DevServer::from_env();
        let ((alice, _stores), (bob, _of_bob)) = (log_in(&server).await, log_in(&server).await);
        let (of_alice, of_bob) = (Hurried::new(&server, &alice), Hurried::new(&server, &bob));
        let mut watch = MatrixWatch::new(server.homeserver_url(), &bob);

        let hours = Duration::from_secs(3 * 60 * 60);
        let (way, rng) = (Way::OwnConnection, SeededRng::new(1));
        let plan = notices::plan(&of_alice, &of_bob, &bob.user_id, way, 3, hours, &DevClock, &rng);
        let plan = plan.await.expect("the server takes them");

        let (mut arrived, mut last) = (String::new(), None);
        let all_came = async {
            loop {
                watch.wait(Duration::from_secs(270)).await.expect("an answer");
                let news = watch.arrived(last.as_ref()).await.expect("the list");
                if news.is_empty() {
                    continue;
                }
                let now = DevClock.now().as_millis();
                for found in &news {
                    writeln!(arrived, "{} {now}", found.event_id).expect("write");
                }
                last = news.into_iter().next();
                let results = notices::measure(&of_bob, &plan, &arrived, &DevClock).await;
                let results = results.expect("ask the server");
                if results.len() == 3 {
                    return results;
                }
            }
        };
        let results = timeout(&DevClock, Duration::from_secs(30), all_came).await;
        for result in results.expect("all come soon") {
            assert_eq!((result.step, result.error), ("notice_own_connection", None));
            assert!(result.ms < 2_000.0, "{} ms", result.ms);
        }
    });
}

/// The development server, which has no name that can be looked up.
struct WithoutNames {
    address: ServerAddress,
    servers: HttpServers,
}

#[async_trait]
impl Servers for WithoutNames {
    async fn find(&self, name: &str) -> Result<FoundServer> {
        assert_eq!(name, self.address.name);
        let api = self.open(&self.address, None);
        let info = api.server_info().await?;
        Ok(FoundServer { info, api })
    }

    fn open(&self, address: &ServerAddress, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        self.servers.open(address, access_token)
    }
}

/// Asks again when the server has had enough: all tests count as one phone.
async fn patiently<T>(ask: impl AsyncFn() -> Result<T>) -> T {
    loop {
        match ask().await {
            Err(refused) if refused.code == M_LIMIT_EXCEEDED => {
                let wait = refused.retry_after_ms.expect("the server says how long");
                DevClock.sleep(Duration::from_millis(wait)).await;
            }
            answer => return answer.expect("the server does it"),
        }
    }
}

/// An app that is open, with an account made for the tests.
struct App {
    server_name: String,
    dir: TempDir,
    account: Account,
    logins: Logins,
    online: Online,
    secrets: Arc<dyn SecretStore>,
}

impl App {
    async fn open(server: &DevServer) -> Self {
        let server_name = server.server_name().await.expect("the development server runs");
        let servers = Arc::new(WithoutNames {
            address: ServerAddress {
                name: server_name.clone(),
                url: server.homeserver_url().to_owned(),
            },
            servers: HttpServers::new(Arc::new(DevClock)).expect("a client"),
        });
        let dir = tempfile::tempdir().expect("a directory");
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let parts = Parts {
            data_dir: dir.path().to_owned(),
            servers: servers.clone(),
            devices: Arc::new(MatrixDevices::new(Arc::new(DevClock))),
            secrets: secrets.clone(),
            clock: Arc::new(DevClock),
            rng: Arc::new(OsRng),
        };
        let account = Account::open(parts).await.expect("open the account");
        let host = Host::new(LifecycleState::Foreground, NetworkState::Wifi);
        let app = Self {
            logins: Logins::new(&account, servers, Arc::new(DevClock)),
            online: Online::start(&account, &host, Arc::new(DevClock), Arc::new(OsRng)),
            server_name,
            dir,
            account,
            secrets,
        };
        patiently(async || app.phone().prepare(&app.server_name, None).await).await;
        app
    }

    fn phone(&self) -> Phone<'_> {
        Phone {
            data_dir: self.dir.path(),
            account: &self.account,
            logins: &self.logins,
            online: &self.online,
            secrets: &self.secrets,
            clock: &DevClock,
        }
    }
}

/// From the account that the phone gets for it to the end, when that is gone:
/// the server takes messages for later from one that it has only just made.
#[test]
fn a_phone_needs_nobody_else_for_the_test_of_the_notices() {
    block_on(async {
        let app = App::open(&DevServer::from_env()).await;
        let phone = app.phone();
        assert_eq!(phone.notices(), Progress::Prepared);
        let day = Duration::from_secs(24 * 60 * 60);
        patiently(async || phone.start_notices(Way::OwnConnection, 48, day, None).await).await;
        let Progress::Started(plan) = phone.notices() else {
            panic!("the test is under way");
        };
        assert_eq!((plan.way, plan.messages), (Way::OwnConnection, 48));
        // The first comes in a minute.
        assert!(phone.measure_notices().await.expect("ask the server").is_empty());
        phone.end().await.expect("end");
        assert_eq!(phone.notices(), Progress::None);
        assert!(app.account.state().account.is_none());
    });
}

/// Two phones that have never heard of each other, each with an account on
/// another server. All of it is real, but both are on this machine.
#[test]
fn two_phones_measure_how_they_connect() {
    block_on(async {
        let (one, two) = (DevServer::from_env(), DevServer::second_from_env());
        let (waiting, asking) = tokio::join!(App::open(&one), App::open(&two));
        let user = waiting.phone().user().expect("the account for the tests");
        let network = Network {
            name: "开发环境".to_owned(),
            in_mainland: false,
        };

        let wait = waiting.online.with(|modules| async move {
            direct::answer(side(&modules), &network, &|| ()).await;
            Ok(())
        });
        let measure = asking.online.with(|modules| async move {
            let side = side(&modules);
            let there = direct::meet(side, &user).await?;
            assert_eq!(there.name, "开发环境");
            let mut results = Vec::new();
            let mut record = |round, result: Measurement| results.push((round, result));
            direct::rounds(side, &user, 3, &mut record).await?;
            Ok(results)
        });
        let mut wait = pin!(wait);
        let results = tokio::select! {
            ended = &mut wait => panic!("the phone does not wait any more: {ended:?}"),
            results = timeout(&DevClock, Duration::from_secs(120), measure) => results.expect("in time"),
        };
        // It closes the last channel as well. The relay of the development
        // environment has 40 ports, and keeps those of a phone that just goes
        // away for ten minutes.
        let still_waits = timeout(&DevClock, Duration::from_secs(1), wait).await;
        assert!(still_waits.is_err(), "{still_waits:?}");
        let results = results.expect("the other phone is there");
        for number in 1..=3 {
            let round = results.iter().filter(|(round, _)| *round == number);
            let steps: Vec<_> = round.map(|(_, result)| (result.step, &result.error)).collect();
            assert!(steps.iter().all(|(_, error)| error.is_none()), "{results:?}");
            for step in ["p2p_answer", "p2p_handshake", "p2p_direct", "p2p_direct_rtt"] {
                assert!(steps.contains(&(step, &None)), "{step}: {results:?}");
            }
        }
    });
}

fn side(modules: &Modules) -> Side<'_> {
    Side {
        matrix: &*modules.login.device.matrix,
        signaling: &*modules.signaling,
        connector: &*modules.connector,
        clock: &DevClock,
    }
}
