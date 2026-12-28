// SPDX-License-Identifier: AGPL-3.0-only

//! The account on a phone with the real parts: the server of the development
//! environment, devices of matrix-sdk with their stores, the archive, and
//! secrets in files. What can go wrong in between is tested with fakes
//! (`src/account/tests.rs`); here is what only a real server can say.

use std::path::Path;

use serde_json::json;
use tempfile::TempDir;
use usir_core::account::{Account, LoginIdentity, Parts, Phase, Reason, State};
use usir_core::login::{LoginOutcome, Logins};
use usir_core::{FileSecretStore, MatrixDevices};
use usir_testkit::block_on;
use usir_testkit::server_api::conformance::{log_in_with_key, sign_up_with_key};
use usir_types::Archive;
use usir_types::archive::Mutation;
use usir_types::server_api::FoundServer;

use super::*;

/// Stands for the messages of the account.
const NOTE: &str = "privacy.note";

/// The development server, which has no name that can be looked up.
#[async_trait]
impl Servers for SynapseHarness {
    async fn find(&self, name: &str) -> Result<FoundServer> {
        assert_eq!(name, self.address.name);
        let api = self.open(None);
        let info = api.server_info().await?;
        Ok(FoundServer { info, api })
    }

    fn open(&self, address: &ServerAddress, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        assert_eq!(*address, self.address);
        self.open(access_token)
    }
}

/// A phone: its data stays in a directory while the app is closed.
pub(super) struct Phone {
    pub(super) dir: TempDir,
    server: Arc<SynapseHarness>,
}

impl Phone {
    pub(super) fn new(server: &Arc<SynapseHarness>) -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            server: server.clone(),
        }
    }

    /// The app starts.
    pub(super) async fn open(&self) -> Account {
        let parts = Parts {
            data_dir: self.dir.path().to_owned(),
            servers: self.server.clone(),
            devices: Arc::new(MatrixDevices::new(Arc::new(SystemClock))),
            secrets: Arc::new(FileSecretStore::new(self.dir.path().join("secrets"))),
            clock: Arc::new(SystemClock),
            rng: Arc::new(OsRng),
        };
        Account::open(parts).await.unwrap()
    }

    pub(super) async fn enter(&self, account: &Account, granted: &LoginResult) {
        let entered = account.enter(&self.server.address, granted, &LoginIdentity::Key);
        entered.await.unwrap();
    }

    /// How many archives and devices are on the phone.
    pub(super) fn places(&self) -> (usize, usize) {
        let count = |kind: &str| std::fs::read_dir(self.dir.path().join(kind)).map_or(0, Iterator::count);
        (count("archive"), count("matrix"))
    }
}

pub(super) fn stands(state: &State) -> (Phase, Option<Reason>) {
    (state.phase, state.reason)
}

pub(super) async fn take_note(account: &Account) {
    let note = Mutation::SetSetting {
        key: NOTE.to_owned(),
        value: Some(json!("hello")),
    };
    account.state().archive.unwrap().commit(vec![note]).await.unwrap();
}

pub(super) async fn has_note(account: &Account) -> bool {
    account.state().archive.unwrap().setting(NOTE).await.unwrap() == Some(json!("hello"))
}

/// Waits for what the server and the phone do in the background.
pub(super) async fn eventually(what: &str, so: impl AsyncFn() -> bool) {
    for _ in 0..200 {
        if so().await {
            return;
        }
        SystemClock.sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}");
}

/// The devices that the server lists for the account.
pub(super) async fn devices_of(state: &State) -> Vec<String> {
    let devices = state.login.as_ref().unwrap().device.matrix.logged_in_devices();
    let devices = devices.await.unwrap().into_iter();
    devices.map(|device| device.device_id.into_string()).collect()
}

#[test]
fn a_mail_makes_an_account_that_stays() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let phone = Phone::new(&server);
        let account = phone.open().await;
        assert_eq!(stands(&account.state()), (Phase::SignedOut, None));
        let logins = Logins::new(&account, server.clone(), Arc::new(SystemClock));
        assert_eq!(logins.server_info(&name).await.unwrap().server_name, name);
        let check = logins.prepare_human_check(&name, LoginMethod::Email).await.unwrap();
        check.solved().await.unwrap();
        let to = server.new_address(LoginMethod::Email);
        let sent = logins.send_code(&name, &to, None).await.unwrap();
        assert!(sent.valid_for > Duration::from_secs(9 * 60), "{sent:?}");
        let code = server.last_code(&to).await;
        let outcome = logins.log_in_with_code(&code, None).await.unwrap();
        assert_eq!(outcome, LoginOutcome::NewAccount);
        let state = account.state();
        assert_eq!(stands(&state), (Phase::SignedIn, None));
        let device = state.login.as_ref().unwrap().device_id.clone();
        assert_eq!(devices_of(&state).await, [device.as_str()]);
        take_note(&account).await;
        drop((state, logins, account));

        // The app starts again: the same device, with the same stores.
        let account = phone.open().await;
        assert_eq!(stands(&account.state()), (Phase::SignedIn, None));
        let login = account.state().login.unwrap();
        assert_eq!(login.device_id, device);
        login.device.matrix.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(login.server.takeover().await.unwrap(), None);
        let identity = LoginIdentity::Email {
            address: to.as_str().to_owned(),
        };
        assert_eq!(account.login_identity().await.unwrap(), Some(identity));

        account.log_out(true).await.unwrap();
        let logged_out = (Phase::ReadOnly, Some(Reason::LoggedOut));
        assert_eq!(stands(&account.state()), logged_out);
        eventually("the server still has the device", async || {
            let takeover = login.server.takeover().await;
            takeover.is_err_and(|refusal| refusal.is_login_over() && !is_listed(&refusal))
        })
        .await;
        drop((login, account));
        let account = phone.open().await;
        assert_eq!(stands(&account.state()), logged_out);
        assert!(has_note(&account).await);
        account.log_out(false).await.unwrap();
        assert_eq!(phone.places(), (0, 0));
        assert_eq!(secrets_in(phone.dir.path()), 0);
    });
}

#[test]
fn a_number_brings_the_account_back_when_the_phone_is_lost() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        // One of mainland China.
        let to = server.new_address(LoginMethod::Phone);
        let log_in = async |account: &Account| {
            let logins = Logins::new(account, server.clone(), Arc::new(SystemClock));
            let sent = logins.send_code(&server.address.name, &to, None).await.unwrap();
            let code = server.last_code(&to).await;
            let outcome = logins.log_in_with_code(&code, None).await.unwrap();
            (outcome, sent.resend_after)
        };
        let lost = Phone::new(&server);
        let account = lost.open().await;
        let (outcome, next_code) = log_in(&account).await;
        assert_eq!(outcome, LoginOutcome::NewAccount);
        let known = account.state().account.unwrap();
        // The phone is gone, with everything on it.
        drop((account, lost));

        SystemClock.sleep(next_code).await;
        let phone = Phone::new(&server);
        let account = phone.open().await;
        let (outcome, _) = log_in(&account).await;
        assert_eq!(outcome, LoginOutcome::ExistingAccount);
        assert_eq!(stands(&account.state()), (Phase::TakeoverPending, None));
        // Nobody has to answer on the lost one.
        account.complete_takeover().await.unwrap();
        let state = account.state();
        assert_eq!(stands(&state), (Phase::SignedIn, None));
        assert_eq!(state.account, Some(known));
        let device = &state.login.as_ref().unwrap().device_id;
        assert_eq!(devices_of(&state).await, [device.as_str()]);
        let identity = LoginIdentity::Phone {
            number: to.as_str().to_owned(),
        };
        assert_eq!(account.login_identity().await.unwrap(), Some(identity));
    });
}

/// Whether the server still lists the device whose login is over.
fn is_listed(refusal: &usir_types::UsirError) -> bool {
    let params = refusal.params.as_ref();
    params.is_some_and(|params| params.soft_logout == Some(true))
}

fn secrets_in(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("secrets")).map_or(0, Iterator::count)
}

#[test]
fn an_account_moves_to_another_phone() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let key = server.new_key();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = old_phone.open().await;
        old_phone.enter(&old, &sign_up_with_key(&*server, &*key).await).await;
        assert_eq!(stands(&old.state()), (Phase::SignedIn, None));
        take_note(&old).await;

        let new = new_phone.open().await;
        new_phone.enter(&new, &log_in_with_key(&*server, &*key).await).await;
        assert_eq!(stands(&new.state()), (Phase::TakeoverPending, None));
        let old_login = old.state().login.unwrap();
        let takeover = old_login.server.takeover().await.unwrap().unwrap();
        assert_eq!(takeover.new_device, new.state().login.unwrap().device_id);
        // The app is closed for a moment on the new phone.
        drop(new);
        let new = new_phone.open().await;
        assert_eq!(stands(&new.state()), (Phase::TakeoverPending, None));
        new.complete_takeover().await.unwrap();
        assert_eq!(stands(&new.state()), (Phase::SignedIn, None));
        assert_eq!(devices_of(&new.state()).await.len(), 1);

        // The old phone hears of it when it asks the server for anything.
        let refusal = old_login.device.matrix.sync_once(Duration::ZERO).await.unwrap_err();
        assert!(refusal.is_login_over() && !is_listed(&refusal), "{refusal}");
        old.refused(&old_login.device_id, &refusal).await;
        assert_eq!(stands(&old.state()), (Phase::ReadOnly, Some(Reason::DeviceGone)));
        assert!(has_note(&old).await);

        // And takes the account back.
        old_phone.enter(&old, &log_in_with_key(&*server, &*key).await).await;
        assert_eq!(stands(&old.state()), (Phase::TakeoverPending, None));
        old.complete_takeover().await.unwrap();
        assert_eq!(stands(&old.state()), (Phase::SignedIn, None));
        assert!(has_note(&old).await);
        eventually("the old device stays on the phone", async || {
            old_phone.places() == (1, 1)
        })
        .await;
    });
}

#[test]
fn a_new_phone_gives_up() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let key = server.new_key();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = old_phone.open().await;
        old_phone.enter(&old, &sign_up_with_key(&*server, &*key).await).await;
        let new = new_phone.open().await;
        new_phone.enter(&new, &log_in_with_key(&*server, &*key).await).await;
        assert_eq!(devices_of(&old.state()).await.len(), 2);
        new.log_out(true).await.unwrap();
        assert_eq!(stands(&new.state()), (Phase::SignedOut, Some(Reason::TakeoverEnded)));
        assert_eq!(new_phone.places(), (0, 0));

        // The account stays where it was.
        let old_login = old.state().login.unwrap();
        eventually("the new device stays", async || {
            devices_of(&old.state()).await.len() == 1
        })
        .await;
        old_login.device.matrix.sync_once(Duration::ZERO).await.unwrap();

        // The next time it goes on to the end.
        new_phone.enter(&new, &log_in_with_key(&*server, &*key).await).await;
        new.complete_takeover().await.unwrap();
        assert_eq!(stands(&new.state()), (Phase::SignedIn, None));
        assert!(old_login.server.takeover().await.unwrap_err().is_login_over());
    });
}

#[test]
fn a_phone_that_lost_its_device_is_no_other_phone() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let key = server.new_key();
        let phone = Phone::new(&server);
        let account = phone.open().await;
        phone.enter(&account, &sign_up_with_key(&*server, &*key).await).await;
        take_note(&account).await;
        drop(account);
        std::fs::remove_dir_all(phone.dir.path().join("matrix")).unwrap();

        let account = phone.open().await;
        assert_eq!(stands(&account.state()), (Phase::ReadOnly, Some(Reason::LogInAgain)));
        let granted = log_in_with_key(&*server, &*key).await;
        assert!(granted.takeover_required);
        phone.enter(&account, &granted).await;
        assert_eq!(stands(&account.state()), (Phase::SignedIn, None));
        assert!(has_note(&account).await);
        assert_eq!(devices_of(&account.state()).await, [granted.device_id.as_str()]);
    });
}
