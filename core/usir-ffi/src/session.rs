// SPDX-License-Identifier: AGPL-3.0-only

//! Between C1 and the login of `usir-core`: what the one calls it and what
//! the other does.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use tokio::sync::watch;
use usir_core::account::{LoginIdentity, Phase, Reason, State};
use usir_core::login::{CodeSent, HumanCheck, LoginOutcome, LoginUnderWay, ServicePrompt};
use usir_core::online;
use usir_types::{Clock, Timestamp, identity, server_api};

use crate::api::app::{AccountSuspension, Connection, NewPhone, SessionPhase, SessionReason, SessionState};
use crate::api::auth;
use crate::api::task::{TaskHandle, TaskProgress};
use crate::backup;
use crate::core::Core;
use crate::task::{TaskReporter, cancelled_error};

/// How often the app hears how far a puzzle is.
const HUMAN_CHECK_EVERY: Duration = Duration::from_millis(200);

/// The step of a task that solves a puzzle.
const HUMAN_CHECK: &str = "human_check";

/// The step of a task that goes page by page: through what the server keeps,
/// or through an archive.
const PAGES: &str = "pages";

/// Gives `listener` what `view` makes of the state now, and later whenever
/// that is something else. Ends when nobody listens any more, which
/// `listener` answers, or with the states.
pub(crate) async fn follow<S, T: Clone + PartialEq>(
    mut states: watch::Receiver<S>,
    view: fn(&S) -> T,
    listener: impl Fn(T) -> bool,
) {
    let mut given = None;
    loop {
        let now = view(&states.borrow_and_update());
        if given.as_ref() != Some(&now) {
            if !listener(now.clone()) {
                return;
            }
            given = Some(now);
        }
        if states.changed().await.is_err() {
            return;
        }
    }
}

pub(crate) fn session_state(state: &State) -> SessionState {
    let state = state.to_the_user();
    // To the app a suspended account is one to read. A phone that is still
    // taking it over goes on with that first.
    let is_suspended = state.phase == Phase::SignedIn && state.suspension.is_some();
    let suspension = state
        .suspension
        .as_ref()
        .filter(|_| state.phase != Phase::TakeoverPending);
    SessionState {
        phase: match state.phase {
            Phase::SignedIn if is_suspended => SessionPhase::ReadOnly,
            Phase::SignedOut => SessionPhase::SignedOut,
            Phase::SignedIn => SessionPhase::SignedIn,
            Phase::TakeoverPending => SessionPhase::TakeoverPending,
            Phase::ReadOnly => SessionPhase::ReadOnly,
            Phase::ArchiveUnavailable => SessionPhase::ArchiveUnavailable,
        },
        user_id: state.account.as_ref().map(|known| known.user_id.as_str().to_owned()),
        reason: state
            .reason
            .map(Into::into)
            .or(is_suspended.then_some(SessionReason::AccountSuspended)),
        suspension: suspension.map(|suspension| AccountSuspension {
            since_ms: suspension.since.as_millis(),
            appeal_until_ms: suspension.appeal_until.as_millis(),
            reason: suspension.reason.map(Into::into),
            message: suspension.message.clone(),
        }),
        new_phone: state.new_phone.as_ref().map(|phone| NewPhone {
            device_id: phone.device_id.as_str().to_owned(),
            name: phone.name.clone(),
        }),
    }
}

impl From<Reason> for SessionReason {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::LoggedOut => Self::LoggedOut,
            Reason::LogInAgain => Self::LogInAgain,
            Reason::DeviceGone => Self::DeviceGone,
            Reason::AccountStopped => Self::AccountStopped,
            Reason::AccountDeleted => Self::AccountDeleted,
            Reason::AccountGone => Self::AccountGone,
            Reason::TakeoverEnded => Self::TakeoverEnded,
            Reason::ArchiveKeyMissing => Self::ArchiveKeyMissing,
            Reason::ArchiveDamaged => Self::ArchiveDamaged,
            Reason::ArchiveTooNew => Self::ArchiveTooNew,
        }
    }
}

impl From<online::Connection> for Connection {
    fn from(connection: online::Connection) -> Self {
        match connection {
            online::Connection::Idle => Self::Idle,
            online::Connection::Connecting => Self::Connecting,
            online::Connection::Connected => Self::Connected,
            online::Connection::NoNetwork => Self::NoNetwork,
            online::Connection::ServerUnreachable => Self::ServerUnreachable,
            online::Connection::WrongDate => Self::WrongDate,
            online::Connection::StorageFull => Self::StorageFull,
        }
    }
}

/// Tells the app how far `check` is, until it is solved or the app stops it.
pub(crate) async fn report_human_check(check: HumanCheck, reporter: TaskReporter, clock: Arc<dyn Clock>) {
    let progress = || {
        reporter.progress(TaskProgress {
            done: check.tries(),
            total: Some(check.average_tries()),
            stage: HUMAN_CHECK.to_owned(),
        });
    };
    let solved = check.solved();
    tokio::pin!(solved);
    let outcome = loop {
        progress();
        tokio::select! {
            biased;
            outcome = &mut solved => break outcome,
            () = reporter.cancelled() => check.stop(),
            () = clock.sleep(HUMAN_CHECK_EVERY) => {}
        }
    };
    progress();
    reporter.finish(outcome);
}

/// See [`auth::AuthApi::export_own_data`].
pub(crate) fn export_own_data(core: &Core, path: PathBuf) -> TaskHandle {
    let copy = core.online.own_data();
    let (task, _) = backup::run(core, move |reporter| {
        async move {
            let progress = |done| {
                reporter.progress(TaskProgress {
                    done,
                    total: None,
                    stage: PAGES.to_owned(),
                });
            };
            tokio::select! {
                biased;
                () = reporter.cancelled() => Err(cancelled_error()),
                written = copy.write(path, progress) => written,
            }
        }
        .boxed()
    });
    task
}

/// See [`auth::AuthApi::archive_state`].
pub(crate) fn archive_state(state: &State) -> auth::ArchiveState {
    let state = state.to_the_user(); // Without an account nobody knows where its archive is.
    let is_closed = state.reason == Some(Reason::ArchiveDamaged) && state.account.is_some();
    auth::ArchiveState {
        damaged: state.is_damaged || is_closed,
        lost: state.losses.as_ref().map(|losses| auth::ArchiveLosses {
            messages: u32::try_from(losses.messages).unwrap_or(u32::MAX),
            settings: losses.settings,
        }),
    }
}

/// See [`auth::AuthApi::repair_archive`].
pub(crate) fn repair_archive(core: &Core) -> TaskHandle {
    let (task, reporter) = TaskHandle::start();
    let step = backup::steps(&reporter);
    let repair = core.online.repair_archive(move |done, all| {
        step(TaskProgress {
            done,
            total: Some(all),
            stage: PAGES.to_owned(),
        })
    });
    core.runtime.spawn(async move { reporter.finish(repair.await) });
    task
}

impl From<auth::LoginMethod> for server_api::LoginMethod {
    fn from(method: auth::LoginMethod) -> Self {
        match method {
            auth::LoginMethod::Email => Self::Email,
            auth::LoginMethod::Phone => Self::Phone,
            auth::LoginMethod::Google => Self::Google,
            auth::LoginMethod::Apple => Self::Apple,
            auth::LoginMethod::Key => Self::Key,
        }
    }
}

impl From<server_api::LoginMethod> for auth::LoginMethod {
    fn from(method: server_api::LoginMethod) -> Self {
        match method {
            server_api::LoginMethod::Email => Self::Email,
            server_api::LoginMethod::Phone => Self::Phone,
            server_api::LoginMethod::Google => Self::Google,
            server_api::LoginMethod::Apple => Self::Apple,
            server_api::LoginMethod::Key => Self::Key,
        }
    }
}

impl From<auth::LoginService> for server_api::LoginService {
    fn from(service: auth::LoginService) -> Self {
        match service {
            auth::LoginService::Google => Self::Google,
            auth::LoginService::Apple => Self::Apple,
        }
    }
}

impl From<server_api::LoginService> for auth::LoginService {
    fn from(service: server_api::LoginService) -> Self {
        match service {
            server_api::LoginService::Google => Self::Google,
            server_api::LoginService::Apple => Self::Apple,
        }
    }
}

impl From<auth::CodeAddress> for server_api::CodeAddress {
    fn from(address: auth::CodeAddress) -> Self {
        match address {
            auth::CodeAddress::Email { address } => Self::Email(address),
            auth::CodeAddress::Phone { number } => Self::Phone(number),
        }
    }
}

impl From<server_api::CodeAddress> for auth::CodeAddress {
    fn from(address: server_api::CodeAddress) -> Self {
        match address {
            server_api::CodeAddress::Email(address) => Self::Email { address },
            server_api::CodeAddress::Phone(number) => Self::Phone { number },
        }
    }
}

impl From<LoginIdentity> for auth::LoginIdentity {
    fn from(identity: LoginIdentity) -> Self {
        match identity {
            LoginIdentity::Email { address } => Self::Email { address },
            LoginIdentity::Phone { number } => Self::Phone { number },
            LoginIdentity::Google { email } => Self::Google { email },
            LoginIdentity::Apple { email } => Self::Apple { email },
            LoginIdentity::Key => Self::Key,
        }
    }
}

impl From<auth::MnemonicLanguage> for identity::MnemonicLanguage {
    fn from(language: auth::MnemonicLanguage) -> Self {
        match language {
            auth::MnemonicLanguage::English => Self::English,
            auth::MnemonicLanguage::ChineseSimplified => Self::ChineseSimplified,
        }
    }
}

impl From<CodeSent> for auth::CodeSent {
    fn from(sent: CodeSent) -> Self {
        let ms = |duration: Duration| u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);
        Self {
            valid_ms: ms(sent.valid_for),
            resend_after_ms: ms(sent.resend_after),
        }
    }
}

impl From<ServicePrompt> for auth::ServicePrompt {
    fn from(prompt: ServicePrompt) -> Self {
        Self {
            nonce: prompt.nonce,
            url: Some(prompt.url),
        }
    }
}

impl From<LoginUnderWay> for auth::LoginUnderWay {
    fn from(login: LoginUnderWay) -> Self {
        match login {
            LoginUnderWay::Code {
                server,
                to,
                invite_code,
                sent,
            } => Self::Code {
                server,
                to: to.into(),
                invite_code,
                sent: sent.into(),
            },
            LoginUnderWay::Service { server, service, url } => Self::Service {
                server,
                service: service.into(),
                url,
            },
        }
    }
}

impl From<LoginOutcome> for auth::LoginOutcome {
    fn from(outcome: LoginOutcome) -> Self {
        match outcome {
            LoginOutcome::NewAccount => Self::NewAccount,
            LoginOutcome::ExistingAccount => Self::ExistingAccount,
        }
    }
}

impl From<server_api::LoginGuard> for auth::LoginGuard {
    fn from(guard: server_api::LoginGuard) -> Self {
        Self {
            available: guard.available,
            enabled: guard.enabled,
            set_at_ms: guard.set.map(Timestamp::as_millis),
            wrong_attempts: guard.wrong_attempts,
            last_wrong_at_ms: guard.last_wrong.map(Timestamp::as_millis),
        }
    }
}

impl From<server_api::ServerInfo> for auth::ServerInfo {
    fn from(info: server_api::ServerInfo) -> Self {
        let methods = |methods: Vec<server_api::LoginMethod>| methods.into_iter().map(Into::into).collect();
        let bytes = |most: Option<u64>| most.and_then(|bytes| i64::try_from(bytes).ok());
        Self {
            server_name: info.server_name,
            version: info.version,
            login_methods: methods(info.login_methods),
            sign_up_methods: methods(info.sign_up_methods),
            invite_code_required: info.invite_code_required,
            retention: auth::ServerRetention {
                private_days: info.retention.dm_days,
                community_days_default: info.retention.community_days_default,
                community_days_min: info.retention.community_days_min,
                community_days_max: info.retention.community_days_max,
            },
            limits: auth::ServerLimits {
                owned_communities: info.limits.owned_communities,
                joined_communities: info.limits.joined_communities,
                members: info.limits.members,
                channels: info.limits.channels,
                file_bytes: bytes(info.limits.file_bytes),
            },
            relay_available: info.relay_available,
            relay_max_file_bytes: bytes(info.relay_max_file_bytes),
            announcements: info.announcements.into_iter().map(Into::into).collect(),
            contact: auth::OperatorContact {
                email: info.contact.email,
                page: info.contact.page,
            },
        }
    }
}

impl From<server_api::Announcement> for auth::Announcement {
    fn from(announcement: server_api::Announcement) -> Self {
        Self {
            id: announcement.id,
            title: announcement.title,
            body: announcement.body,
            language: announcement.language,
            updated_at_ms: announcement.updated.as_millis(),
            unread: false,
        }
    }
}

impl From<online::OwnServer> for auth::ServerInfo {
    fn from(server: online::OwnServer) -> Self {
        let announcements = server.info.announcements.iter();
        let unread: Vec<_> = announcements.map(|now| server.is_unread(now)).collect();
        let mut info = Self::from(server.info);
        for (announcement, unread) in info.announcements.iter_mut().zip(unread) {
            announcement.unread = unread;
        }
        info
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    use futures::stream::{BoxStream, StreamExt};
    use tempfile::TempDir;
    use tokio::sync::watch;
    use usir_core::SystemClock;
    use usir_core::account::Parts;
    use usir_testkit::clock::ManualClock;
    use usir_testkit::matrix::{FakeDevices, FakeMatrix};
    use usir_testkit::platform::{MemorySecretStore, SeededRng};
    use usir_testkit::server_api::{FakeServer, FakeServers};
    use usir_testkit::transport::FakeLocalNetwork;
    use usir_types::clock::timeout;
    use usir_types::error::codes::M_USER_DEACTIVATED;
    use usir_types::error_codes::{USIR_AUTH_CODE_INVALID, USIR_AUTH_TAKEOVER_NOT_FOUND};
    use usir_types::push::codes::SERVICE_NOT_SUPPORTED;
    use usir_types::{Clock, ErrorKind, JoinMode, UserId, UsirError};

    use super::*;
    use crate::api::app::{AppConfig, HostServices, NetworkKind};
    use crate::api::auth::AuthApi;
    use crate::api::push::{NoticePlace, PushApi, PushTarget};
    use crate::api::reports::ReportReason;
    use crate::core::Core;

    pub(crate) mod chats;
    mod keys;
    mod own_data;
    mod reauth;
    mod reopen;
    mod repair;
    mod security;
    mod settings;

    pub(crate) const SERVER: &str = "fake.usir.test";

    /// A server and the phones of its accounts.
    pub(crate) struct World {
        pub(crate) clock: ManualClock,
        pub(crate) matrix: FakeMatrix,
        pub(crate) server: FakeServer,
        servers: FakeServers,
        devices: FakeDevices,
        /// The Wi-Fi that all of them are in.
        pub(crate) nearby: FakeLocalNetwork,
        /// How many phones there were. Each one has a randomness of its own:
        /// two that write at the same time give their messages other IDs.
        phones: AtomicU64,
    }

    /// A phone with the app open.
    pub(crate) struct Phone {
        pub(crate) core: Arc<Core>,
        pub(crate) auth: AuthApi,
        /// What the app has heard of the session.
        heard: Arc<Mutex<Vec<SessionState>>>,
        secrets: Arc<MemorySecretStore>,
        dir: TempDir,
    }

    /// What the app shows of a stream: the latest that came.
    pub(crate) struct Screen<T>(watch::Receiver<Option<T>>);

    impl<T: Clone + Send + Sync + 'static> Screen<T> {
        pub(crate) fn of(mut stream: BoxStream<'static, T>) -> Self {
            let (shown, screen) = watch::channel(None);
            tokio::spawn(async move {
                while let Some(now) = stream.next().await {
                    shown.send_replace(Some(now));
                }
            });
            Self(screen)
        }

        /// One that shows what is in `screen`.
        pub(crate) fn on(screen: watch::Receiver<Option<T>>) -> Self {
            Self(screen)
        }

        /// Waits until it shows what is `so`.
        pub(crate) async fn shows(&mut self, so: impl Fn(&T) -> bool) -> T {
            let is_so = self.0.wait_for(|shown| shown.as_ref().is_some_and(&so));
            let shown = timeout(&SystemClock, Duration::from_secs(20), is_so).await;
            let shown = shown.expect("it does not show").expect("the stream has ended");
            shown.clone().expect("something shows")
        }

        /// Waits until nothing can come any more, and gives what came last.
        pub(crate) async fn ends(mut self) -> Option<T> {
            let ends = async { while self.0.changed().await.is_ok() {} };
            let ended = timeout(&SystemClock, Duration::from_secs(20), ends).await;
            ended.expect("it goes on");
            self.0.borrow().clone()
        }
    }

    impl World {
        pub(crate) fn new() -> Self {
            let clock = ManualClock::default();
            let matrix = FakeMatrix::with_clock(SERVER, Arc::new(clock.clone()));
            matrix.have_stores_take_turns();
            let nearby = FakeLocalNetwork::new(Arc::new(clock.clone()), Arc::new(SeededRng::new(0)));
            let world = Self {
                clock,
                server: FakeServer::new(&matrix),
                matrix,
                servers: FakeServers::new(),
                devices: FakeDevices::new(),
                nearby,
                phones: AtomicU64::default(),
            };
            world.servers.add(&world.server);
            world.devices.add(&world.matrix);
            world
        }

        /// The operator suspends the account `user`, or lifts that.
        pub(crate) fn suspend(&self, user: &UserId, suspended: bool) {
            let since = self.clock.now();
            let suspension = server_api::Suspension {
                since,
                appeal_until: since.saturating_add(Duration::from_secs(30 * 24 * 60 * 60)),
                reason: Some(usir_types::ReportReason::Spam),
                message: Some("三次了。\n再有就删掉。".to_owned()),
            };
            self.server.set_suspension(user, suspended.then_some(suspension));
        }

        /// Waits for `what` while the time goes on, by `step` every few
        /// milliseconds.
        pub(crate) async fn meanwhile<T>(&self, step: Duration, what: impl Future<Output = T>) -> T {
            let time = async {
                loop {
                    self.clock.advance(step);
                    SystemClock.sleep(Duration::from_millis(5)).await;
                }
            };
            tokio::select! {
                it = what => it,
                () = time => unreachable!("it goes on for ever"),
            }
        }

        pub(crate) async fn phone(&self) -> Phone {
            self.phone_in(tempfile::tempdir().unwrap()).await
        }

        /// A phone with the app's data directory `dir`, and its cache
        /// directory in there.
        pub(crate) async fn phone_in(&self, dir: TempDir) -> Phone {
            self.open(dir, Arc::default()).await
        }

        /// The app of `phone` was closed, and the user opens it again. The
        /// time goes on, for what the app before may have to finish.
        async fn open_again(&self, phone: Phone) -> Phone {
            let Phone {
                dir,
                secrets,
                core,
                auth,
                ..
            } = phone;
            drop((core, auth));
            self.meanwhile(Duration::from_millis(5), self.open(dir, secrets)).await
        }

        async fn open(&self, dir: TempDir, secrets: Arc<MemorySecretStore>) -> Phone {
            let parts = Parts {
                data_dir: dir.path().to_owned(),
                servers: Arc::new(self.servers.clone()),
                devices: Arc::new(self.devices.clone()),
                secrets: secrets.clone(),
                clock: Arc::new(self.clock.clone()),
                rng: Arc::new(SeededRng::new(self.phones.fetch_add(1, Ordering::Relaxed) + 1)),
            };
            fs::create_dir_all(cache(dir.path())).unwrap();
            let nearby = Arc::new(self.nearby.connector());
            let opens = Core::assemble(config(), host(dir.path()), parts, nearby);
            let core = Core::open_anew(dir.path(), opens).await.unwrap();
            let heard: Arc<Mutex<Vec<_>>> = Arc::default();
            let listener = {
                let heard = heard.clone();
                move |state| {
                    heard.lock().unwrap().push(state);
                    true
                }
            };
            tokio::spawn(follow(core.account.states(), session_state, listener));
            Phone {
                auth: AuthApi::new(core.clone()),
                core,
                heard,
                secrets,
                dir,
            }
        }
    }

    impl Phone {
        /// Waits until the app has heard that the session is `state`. Files
        /// are written before it does.
        pub(crate) async fn hears(&self, state: SessionState) {
            for _ in 0..2000 {
                if self.heard.lock().unwrap().last() == Some(&state) {
                    return;
                }
                SystemClock.sleep(Duration::from_millis(5)).await;
            }
            panic!("{state:?} is not the last of {:?}", self.heard.lock().unwrap());
        }

        /// Logs in as the owner of `address`, and gives the account.
        pub(crate) async fn log_in(&self, world: &World, address: &str) -> (auth::LoginOutcome, Option<String>) {
            let outcome = self.try_log_in(world, address).await.unwrap();
            (outcome, self.core.user_id())
        }

        /// The same where the server may not let them in.
        async fn try_log_in(&self, world: &World, address: &str) -> Result<auth::LoginOutcome, UsirError> {
            let code = self.gets_a_code(world, address).await;
            self.auth.log_in_with_code(code, None).await
        }

        /// The code that the server sends to the owner of `address`.
        async fn gets_a_code(&self, world: &World, address: &str) -> String {
            world.clock.advance(Duration::from_secs(60));
            let to = auth::CodeAddress::Email {
                address: address.to_owned(),
            };
            let sent = self.auth.send_login_code(SERVER.to_owned(), to, None).await.unwrap();
            assert_eq!((sent.valid_ms, sent.resend_after_ms), (600_000, 60_000));
            let code = world
                .server
                .last_code(&server_api::CodeAddress::Email(address.to_owned()));
            code.unwrap()
        }
    }

    fn config() -> AppConfig {
        AppConfig {
            app_version: "0.0.0".to_owned(),
            locale: "en".to_owned(),
        }
    }

    fn host(dir: &Path) -> HostServices {
        HostServices {
            data_dir: dir.to_string_lossy().into_owned(),
            cache_dir: cache(dir).to_string_lossy().into_owned(),
            foreground: true,
            network: NetworkKind::Wifi,
        }
    }

    /// The cache directory of a phone with the data directory `dir`.
    pub(crate) fn cache(dir: &Path) -> PathBuf {
        dir.join("cache")
    }

    pub(crate) fn state(phase: SessionPhase, user_id: Option<&str>, reason: Option<SessionReason>) -> SessionState {
        SessionState {
            phase,
            user_id: user_id.map(str::to_owned),
            reason,
            suspension: None,
            new_phone: None,
        }
    }

    #[tokio::test]
    async fn an_account_moves_from_one_phone_to_another() {
        let world = World::new();
        let old = world.phone().await;
        old.hears(state(SessionPhase::SignedOut, None, None)).await;
        assert!(old.auth.login_identity().await.unwrap().is_none());
        let (outcome, user) = old.log_in(&world, "alice@mail.test").await;
        assert_eq!(outcome, auth::LoginOutcome::NewAccount);
        old.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
        let identity = auth::LoginIdentity::Email {
            address: "alice@mail.test".to_owned(),
        };
        assert!(old.auth.login_identity().await.unwrap() == Some(identity));

        let new = world.phone().await;
        let logged_in = new.log_in(&world, "alice@mail.test").await;
        assert_eq!(logged_in, (auth::LoginOutcome::ExistingAccount, user.clone()));
        new.hears(state(SessionPhase::TakeoverPending, user.as_deref(), None))
            .await;
        // The old phone notices it by itself, and also when it is over.
        let taking_over = NewPhone {
            device_id: new.core.account.state().login.unwrap().device_id.into_string(),
            name: None,
        };
        old.hears(SessionState {
            new_phone: Some(taking_over),
            ..state(SessionPhase::SignedIn, user.as_deref(), None)
        })
        .await;
        new.auth.complete_takeover().await.unwrap();
        new.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
        let gone = Some(SessionReason::DeviceGone);
        old.hears(state(SessionPhase::ReadOnly, user.as_deref(), gone)).await;
        old.auth.log_out(false).await.unwrap();
        old.hears(state(SessionPhase::SignedOut, None, None)).await;
        let over = old.auth.complete_takeover().await.unwrap_err();
        assert_eq!(over.code, USIR_AUTH_TAKEOVER_NOT_FOUND);

        new.auth.log_out(true).await.unwrap();
        let kept = Some(SessionReason::LoggedOut);
        new.hears(state(SessionPhase::ReadOnly, user.as_deref(), kept)).await;
    }

    /// The phone may close it while the user is in another app, for the code
    /// or to log in to Google.
    #[tokio::test]
    async fn the_app_says_where_a_login_was_when_it_was_closed() {
        let world = World::new();
        let phone = world.phone().await;
        assert!(phone.auth.login_under_way().await.is_none());

        world.server.add_invite_code("friends", 1);
        let server = SERVER.to_owned();
        let to = auth::CodeAddress::Email {
            address: "alice@mail.test".to_owned(),
        };
        let invite_code = Some("friends".to_owned());
        let sent = phone
            .auth
            .send_login_code(server.clone(), to.clone(), invite_code.clone());
        let sent = sent.await.unwrap();
        let before = world.clock.now();
        let phone = world.open_again(phone).await;
        let passed = world.clock.now().saturating_duration_since(before);
        let passed = u32::try_from(passed.as_millis()).unwrap();
        let code = auth::LoginUnderWay::Code {
            server: server.clone(),
            to,
            invite_code,
            sent: auth::CodeSent {
                valid_ms: sent.valid_ms - passed,
                resend_after_ms: sent.resend_after_ms - passed,
            },
        };
        assert!(phone.auth.login_under_way().await == Some(code));

        let service = auth::LoginService::Google;
        let prompt = phone.auth.start_service_login(server.clone(), service).await.unwrap();
        let phone = world.open_again(phone).await;
        let page = auth::LoginUnderWay::Service {
            server,
            service,
            url: prompt.url.unwrap(),
        };
        assert!(phone.auth.login_under_way().await == Some(page));

        phone.auth.log_out(false).await.unwrap();
        let phone = world.open_again(phone).await;
        assert!(phone.auth.login_under_way().await.is_none());
    }

    /// What the app gets to know of a [`World::suspend`] at `since_ms`.
    fn told(since_ms: i64) -> AccountSuspension {
        AccountSuspension {
            since_ms,
            appeal_until_ms: since_ms + 2_592_000_000,
            reason: Some(ReportReason::Spam),
            message: Some("三次了。\n再有就删掉。".to_owned()),
        }
    }

    /// To the app it is an account to read, although its login goes on.
    #[tokio::test]
    async fn the_operator_suspends_an_account() {
        let step = Duration::from_secs(10);
        let world = World::new();
        let old = world.phone().await;
        let (_, user) = old.log_in(&world, "alice@mail.test").await;
        let signed_in = state(SessionPhase::SignedIn, user.as_deref(), None);
        old.hears(signed_in.clone()).await;

        let account = UserId::new(user.clone().unwrap());
        let since_ms = world.clock.now().as_millis();
        world.suspend(&account, true);
        let suspended = SessionState {
            suspension: Some(told(since_ms)),
            ..state(
                SessionPhase::ReadOnly,
                user.as_deref(),
                Some(SessionReason::AccountSuspended),
            )
        };
        world.meanwhile(step, old.hears(suspended.clone())).await;
        assert!(!format!("{suspended:?}").contains("三次"));

        // It moves to another phone all the same, which takes it over first.
        let new = world.phone().await;
        new.log_in(&world, "alice@mail.test").await;
        new.hears(state(SessionPhase::TakeoverPending, user.as_deref(), None))
            .await;
        let taking_over = NewPhone {
            device_id: new.core.account.state().login.unwrap().device_id.into_string(),
            name: None,
        };
        old.hears(SessionState {
            new_phone: Some(taking_over),
            ..suspended.clone()
        })
        .await;
        new.auth.complete_takeover().await.unwrap();
        let gone = Some(SessionReason::DeviceGone);
        old.hears(state(SessionPhase::ReadOnly, user.as_deref(), gone)).await;
        world.meanwhile(step, new.hears(suspended)).await;

        world.suspend(&account, false);
        world.meanwhile(step, new.hears(signed_in)).await;
    }

    /// The server only says that it does not know the phone any more.
    #[tokio::test]
    async fn the_operator_stops_an_account() {
        let step = Duration::from_secs(10);
        let world = World::new();
        let phone = world.phone().await;
        let (_, user) = phone.log_in(&world, "alice@mail.test").await;
        phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
        let (account, suspension) = (UserId::new(user.clone().unwrap()), told(world.clock.now().as_millis()));
        world.suspend(&account, true);
        let hears = |reason| {
            phone.hears(SessionState {
                suspension: Some(suspension.clone()),
                ..state(SessionPhase::ReadOnly, user.as_deref(), Some(reason))
            })
        };
        world.meanwhile(step, hears(SessionReason::AccountSuspended)).await;

        world.clock.advance(Duration::from_secs(30 * 24 * 60 * 60));
        world.server.stop_account(&account);
        world.meanwhile(step, hears(SessionReason::AccountStopped)).await;
        let refused = phone.try_log_in(&world, "alice@mail.test").await.unwrap_err();
        assert_eq!(refused.code, M_USER_DEACTIVATED);
        hears(SessionReason::AccountGone).await;
    }

    #[tokio::test]
    async fn whoever_logs_in_is_registered_for_push() {
        let world = World::new();
        let phone = world.phone().await;
        let push = PushApi::new(phone.core.clone());
        let mut states = phone.core.push.states();
        let at = |host| PushTarget::WebPush {
            endpoint: format!("https://{host}/phone"),
        };
        push.register(at("fcm.googleapis.com")).await.unwrap();
        let refused = push.register(at("push.usir.test")).await.unwrap_err();
        assert_eq!(refused.code, SERVICE_NOT_SUPPORTED);

        let (_, user) = phone.log_in(&world, "alice@mail.test").await;
        let user = user.unwrap().into();
        states.wait_for(|state| state.registered).await.unwrap();
        assert_eq!(world.matrix.pushers_of(&user).len(), 1);

        push.unregister().await.unwrap();
        for _ in 0..1000 {
            tokio::task::yield_now().await;
        }
        assert_eq!(world.matrix.pushers_of(&user), []);
    }

    #[tokio::test]
    async fn a_notice_leads_to_a_channel() {
        let world = World::new();
        let phone = world.phone().await;
        let push = PushApi::new(phone.core.clone());
        phone.log_in(&world, "alice@mail.test").await;
        let new = server_api::NewCommunity {
            name: "Book club".to_owned(),
            description: None,
            avatar: None,
            join_mode: JoinMode::Open,
            retention_days: None,
        };
        let created = phone.core.online.with(|modules| async move {
            let engine = modules.communities.engine().await;
            let (community, _) = engine.create(new).await?;
            for _ in 0..2000 {
                let view = engine.view(&community.space_id).unwrap();
                let mut channels = view.channels.into_iter();
                if let Some(channel) = channels.find(|channel| channel.key == "general") {
                    return Ok((community.id(), channel.room.unwrap()));
                }
                SystemClock.sleep(Duration::from_millis(5)).await;
            }
            panic!("the channels do not show");
        });
        let (community_id, room) = created.await.unwrap();
        let place = push.place_of(room.into_string()).await.unwrap();
        let channel = NoticePlace::Channel {
            community_id,
            channel_id: "general".to_owned(),
        };
        assert_eq!(place, Some(channel));
    }

    #[tokio::test]
    async fn a_puzzle_is_a_task() {
        let world = World::new();
        let phone = world.phone().await;
        let prepare = async || {
            let task = phone
                .auth
                .prepare_human_check(SERVER.to_owned(), auth::LoginMethod::Email);
            task.await.unwrap()
        };
        prepare().await.wait().await.unwrap();
        // It waits for the code.
        assert_eq!(world.clock.pending_sleeps(), 0);
        phone.log_in(&world, "alice@mail.test").await;

        world.server.set_difficulty(60);
        let (task, same) = (prepare().await, prepare().await);
        task.cancel().await.unwrap();
        for task in [task, same] {
            assert_eq!(task.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
        }
    }

    #[tokio::test]
    async fn errors_keep_what_the_app_needs() {
        let world = World::new();
        let phone = world.phone().await;
        let refused = phone.auth.log_in_with_code("123456".to_owned(), None).await;
        assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput);
        let nobody = phone.auth.server_info("nobody.usir.test".to_owned()).await;
        assert_eq!(nobody.unwrap_err().kind, ErrorKind::Network);
        let to = auth::CodeAddress::Phone {
            number: "+86 138 0013 8000".to_owned(),
        };
        phone.auth.send_login_code(SERVER.to_owned(), to, None).await.unwrap();
        let sent_to = server_api::CodeAddress::Phone("+8613800138000".to_owned());
        let wrong = match world.server.last_code(&sent_to).unwrap().as_str() {
            "000000" => "000001",
            _ => "000000",
        };
        let refused = phone.auth.log_in_with_code(wrong.to_owned(), None).await.unwrap_err();
        assert_eq!(refused.code, USIR_AUTH_CODE_INVALID);
        assert_eq!(refused.params.unwrap().attempts_left, Some(4));
    }

    #[tokio::test]
    async fn a_server_says_what_it_is_like() {
        let world = World::new();
        world.server.set_info(|info| {
            info.sign_up_methods = vec![server_api::LoginMethod::Email];
            info.relay_max_file_bytes = Some(u64::MAX);
            info.announcements = vec![server_api::Announcement {
                id: "0123456789012345678901".to_owned(),
                updated: Timestamp::from_millis(7),
                title: None,
                body: "Text".to_owned(),
                language: None,
            }];
            info.contact.page = Some("https://example.org/help".to_owned());
        });
        let phone = world.phone().await;
        let info = phone.auth.server_info(format!(" {SERVER}")).await.unwrap();
        assert_eq!(info.server_name, SERVER);
        assert_eq!(info.sign_up_methods, [auth::LoginMethod::Email]);
        assert_eq!(info.login_methods.len(), 5);
        assert_eq!(
            (info.retention.private_days, info.limits.members),
            (Some(3), Some(5000))
        );
        assert_eq!(
            (info.relay_max_file_bytes, info.limits.file_bytes),
            (None, Some(100 << 20))
        );
        assert_eq!(
            (info.announcements[0].updated_at_ms, info.announcements[0].unread),
            (7, false)
        );
        let contact = auth::OperatorContact {
            email: None,
            page: Some("https://example.org/help".to_owned()),
        };
        assert_eq!(info.contact, contact);
    }

    #[tokio::test]
    async fn a_listener_that_is_gone_hears_nothing_more() {
        let (sender, states) = watch::channel(1);
        let heard = Arc::new(Mutex::new(Vec::new()));
        let listener = {
            let heard = heard.clone();
            move |state| {
                heard.lock().unwrap().push(state);
                heard.lock().unwrap().len() < 3
            }
        };
        let following = tokio::spawn(follow(states, |state| state / 2, listener));
        tokio::task::yield_now().await;
        for state in 2..10 {
            sender.send_replace(state);
            tokio::task::yield_now().await;
        }
        following.await.unwrap();
        assert_eq!(*heard.lock().unwrap(), [0, 1, 2]);
        assert_eq!(sender.receiver_count(), 0);
    }
}
