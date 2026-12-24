// SPDX-License-Identifier: AGPL-3.0-only

//! The account that is made for the tests on a phone, on the fakes. What they
//! do with it needs a real server: `tests/devserver.rs`.

use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;
use usir_core::account::{Account, Parts, Phase};
use usir_core::login::Logins;
use usir_core::{Host, Online};
use usir_measure::notices::Way;
use usir_measure::phone::{Phone, Progress, codes};
use usir_testkit::block_on;
use usir_testkit::clock::ManualClock;
use usir_testkit::matrix::{FakeDevices, FakeMatrix};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_testkit::server_api::{FakeServer, FakeServers};
use usir_types::error::codes::{INVALID_INPUT, M_UNKNOWN_TOKEN, NO_SESSION};
use usir_types::error_codes::USIR_AUTH_INVITE_CODE_REQUIRED;
use usir_types::identity::MnemonicLanguage;
use usir_types::{ErrorKind, LifecycleState, NetworkState, SecretStore, UserId, UsirError};

const SERVER: &str = "fake.usir.test";

/// The app on a phone.
struct App {
    dir: TempDir,
    server: FakeServer,
    account: Account,
    logins: Logins,
    online: Online,
    secrets: Arc<dyn SecretStore>,
    clock: ManualClock,
}

impl App {
    async fn open() -> Self {
        let (dir, clock) = (tempfile::tempdir().expect("a directory"), ManualClock::default());
        let matrix = FakeMatrix::with_clock(SERVER, Arc::new(clock.clone()));
        let (server, servers) = (FakeServer::new(&matrix), FakeServers::new());
        servers.add(&server);
        let devices = FakeDevices::new();
        devices.add(&matrix);
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let parts = Parts {
            data_dir: dir.path().to_owned(),
            servers: Arc::new(servers.clone()),
            devices: Arc::new(devices),
            secrets: secrets.clone(),
            clock: Arc::new(clock.clone()),
            rng: Arc::new(SeededRng::new(1)),
        };
        let account = Account::open(parts).await.expect("open the account");
        let host = Host::new(LifecycleState::Foreground, NetworkState::Wifi);
        let rng = Arc::new(SeededRng::new(2));
        Self {
            logins: Logins::new(&account, Arc::new(servers), Arc::new(clock.clone())),
            online: Online::start(&account, &host, Arc::new(clock.clone()), rng),
            dir,
            server,
            account,
            secrets,
            clock,
        }
    }

    fn phone(&self) -> Phone<'_> {
        Phone {
            data_dir: self.dir.path(),
            account: &self.account,
            logins: &self.logins,
            online: &self.online,
            secrets: &self.secrets,
            clock: &self.clock,
        }
    }

    fn user(&self) -> Option<UserId> {
        self.account.state().account.map(|account| account.user_id)
    }

    fn has_files(&self) -> bool {
        self.dir.path().join("test_account").exists()
    }
}

#[test]
fn an_account_is_made_for_the_test_and_goes_with_it() {
    block_on(async {
        let app = App::open().await;
        app.server.set_info(|info| info.invite_code_required = true);
        app.server.add_invite_code("welcome", 1);
        let phone = app.phone();
        assert_eq!(phone.notices(), Progress::None);
        let uninvited = phone.prepare(SERVER, None).await.expect_err("needs a code");
        assert_eq!(uninvited.code, USIR_AUTH_INVITE_CODE_REQUIRED);
        assert_eq!(phone.notices(), Progress::None);
        let waiting = app.account.waiting_key().await.expect("the key store").expect("a key");

        // The same key, so an account whose making was not confirmed is found.
        phone.prepare(SERVER, Some("welcome")).await.expect("prepare");
        assert_eq!(phone.notices(), Progress::Prepared);
        assert_eq!(app.user().as_ref(), Some(waiting.user_id()));
        phone.prepare(SERVER, None).await.expect("nothing to do");
        assert_eq!(app.user().as_ref(), Some(waiting.user_id()));
        let day = Duration::from_secs(24 * 60 * 60);
        let too_many = phone.start_notices(Way::Google, 101, day, None).await;
        assert_eq!(too_many.expect_err("too many").code, INVALID_INPUT);

        phone.end().await.expect("end");
        assert_eq!((phone.notices(), app.user()), (Progress::None, None));
        assert!(!app.has_files());
    });
}

#[test]
fn another_account_comes_when_the_server_has_ended_the_login() {
    block_on(async {
        let app = App::open().await;
        let phone = app.phone();
        phone.prepare(SERVER, None).await.expect("prepare");
        let (before, login) = (app.user(), app.account.state().login.expect("a login"));
        std::fs::write(app.dir.path().join("test_account/plan.json"), "from before").expect("write");
        let refusal = UsirError::new(ErrorKind::Unauthorized, M_UNKNOWN_TOKEN, "the server has ended it");
        app.account.refused(&login.device_id, &refusal).await;
        assert_eq!(app.account.state().phase, Phase::ReadOnly);
        assert_eq!(phone.notices(), Progress::None);

        phone.prepare(SERVER, None).await.expect("prepare again");
        assert_eq!(phone.notices(), Progress::Prepared);
        assert_ne!(app.user(), before);
        assert!(!app.dir.path().join("test_account/plan.json").exists());
    });
}

/// On iOS the measuring app has the ID of the real one, so it can find an
/// account that somebody uses.
#[test]
fn the_account_of_a_user_is_left_alone() {
    block_on(async {
        let app = App::open().await;
        let phone = app.phone();
        let refused = async || {
            let prepare = phone.prepare(SERVER, None).await.expect_err("in use");
            assert_eq!(
                (prepare.kind, prepare.code.as_str()),
                (ErrorKind::Conflict, codes::ACCOUNT_IN_USE)
            );
            let start = phone.start_notices(Way::Google, 1, Duration::from_secs(60), None).await;
            assert_eq!(start.expect_err("no account for the test").code, NO_SESSION);
            phone.end().await.expect("nothing to end");
            assert!(!app.has_files());
        };

        let key = app.account.create_key(SERVER, MnemonicLanguage::English).await;
        let key = key.expect("a key").user_id().clone();
        refused().await;
        let waiting = app
            .account
            .waiting_key()
            .await
            .expect("the key store")
            .expect("the key");
        assert_eq!(*waiting.user_id(), key);

        app.account.key_is_backed_up(&key).await.expect("backed up");
        app.logins.register_key(None).await.expect("sign up");
        refused().await;
        let state = app.account.state();
        assert_eq!((state.phase, app.user()), (Phase::SignedIn, Some(key)));
    });
}
