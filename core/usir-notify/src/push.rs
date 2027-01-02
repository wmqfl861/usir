// SPDX-License-Identifier: AGPL-3.0-only

//! Registering this phone for push with the homeserver of its account (C6,
//! `contracts/events/push/README.md`).
//!
//! The system of the phone says where its push service finds the phone
//! ([`PushTarget`]), at every start of the app and whenever that changes.
//! [`pusher`] makes the registration from it, and [`keep`] sees to it that the
//! server has that one for this device and no other. [`Registration`] does so
//! while the app runs, for whoever is logged in, and again when the server
//! could not be reached or has dropped the registration. An Android phone does
//! it while the app is closed, too (`entry.rs`). What then arrives there is
//! read by [`webpush`](crate::webpush).

use std::fmt;
use std::future::{Future, pending};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures::channel::mpsc;
use futures::stream::{self, BoxStream};
use futures::{FutureExt, Stream, StreamExt, select_biased};
use serde_json::{Map, Value, json};
use tokio::sync::watch;
use usir_core::account::{Account, Login, Phase, State};
use usir_types::constants::{APP_ID, PUSH_GATEWAY_URL, PUSH_SERVICES};
use usir_types::push::{Pusher, codes};
use usir_types::{Clock, Connectivity, DeviceId, ErrorKind, NetworkState, Pushers, Result, SecretStore, UsirError};

use crate::webpush::PushKeys;

/// The longest push key that Matrix allows, in bytes.
const MAX_PUSHKEY: usize = 512;

/// The longest address at a push service that the contract allows.
const MAX_ENDPOINT: usize = 2048;

/// The host of Google's push service.
const GOOGLE: &str = "fcm.googleapis.com";

/// Where the push service of this phone finds it.
#[derive(Clone, PartialEq, Eq)]
pub enum PushTarget {
    /// Apple's push service.
    Apple {
        /// The device token as the system gives it.
        token: Vec<u8>,
        /// Whether the token is one of Apple's sandbox, which serves apps that
        /// Xcode installed.
        sandbox: bool,
    },
    /// One that takes web pushes: Google's, on phones that have its services,
    /// or the one of the user's UnifiedPush distributor. The gateway encrypts
    /// for the [`PushKeys`] of the phone, so the service reads nothing.
    WebPush {
        /// The address at the push service that belongs to this phone.
        endpoint: String,
    },
}

/// Never shows where the phone is reached.
impl fmt::Debug for PushTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Apple { sandbox: false, .. } => "Apple",
            Self::Apple { sandbox: true, .. } => "Apple (sandbox)",
            Self::WebPush { .. } => "WebPush",
        })
    }
}

/// By which way signals come to this phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushWay {
    /// Apple's push service.
    Apple,
    /// Google's.
    Google,
    /// The one of the user's UnifiedPush distributor.
    UnifiedPush {
        /// Its host.
        service: String,
    },
}

/// The push gateway that the app uses, and the push services that it sends
/// to.
#[derive(Clone, Debug)]
pub struct Gateway {
    /// Where homeservers send the signals for the app.
    pub url: String,
    /// The hosts of the push services that the gateway sends web pushes to. It
    /// drops what is for another one without telling anyone.
    pub services: Vec<String>,
}

impl Default for Gateway {
    /// The project's gateway, as the app is built.
    fn default() -> Self {
        Self {
            url: PUSH_GATEWAY_URL.to_owned(),
            services: PUSH_SERVICES.iter().map(|&host| host.to_owned()).collect(),
        }
    }
}

impl Gateway {
    /// By which way a signal gets to `target`. Fails with
    /// [`codes::SERVICE_NOT_SUPPORTED`] when the gateway does not send to the
    /// push service, and with `InvalidInput` when `target` is malformed.
    pub fn way(&self, target: &PushTarget) -> Result<PushWay> {
        let endpoint = match target {
            PushTarget::Apple { token, .. } if token.is_empty() || STANDARD.encode(token).len() > MAX_PUSHKEY => {
                return Err(UsirError::invalid_input("the push service gave no usable token"));
            }
            PushTarget::Apple { .. } => return Ok(PushWay::Apple),
            PushTarget::WebPush { endpoint } => endpoint,
        };
        let Some(rest) = endpoint
            .strip_prefix("https://")
            .filter(|_| endpoint.len() <= MAX_ENDPOINT)
        else {
            return Err(UsirError::invalid_input("the push service gave no usable address"));
        };
        // The gateway compares the whole authority of the address with its
        // list, so one with a port or a user is another host.
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let Some(service) = self.services.iter().find(|known| known.eq_ignore_ascii_case(host)) else {
            return Err(UsirError::new(
                ErrorKind::Unsupported,
                codes::SERVICE_NOT_SUPPORTED,
                "the push gateway does not send to this push service",
            ));
        };
        Ok(match service.as_str() {
            GOOGLE => PushWay::Google,
            _ => PushWay::UnifiedPush {
                service: service.clone(),
            },
        })
    }
}

/// The registration of `device`, which this phone is, at `target`. Fails as
/// [`Gateway::way`] does. A web push needs the [`PushKeys`] in `secrets`, and
/// makes them when they are not there.
///
/// It says no more about the phone and its user than it has to: the names in
/// it are the same on every phone, and so is the language, as what arrives has
/// no text.
pub async fn pusher(
    gateway: &Gateway,
    device: &DeviceId,
    target: &PushTarget,
    secrets: &dyn SecretStore,
) -> Result<Pusher> {
    let way = gateway.way(target)?;
    let mut data = json!({
        "url": gateway.url,
        "format": "event_id_only",
        "org.matrix.msc4076.disable_badge_count": true,
    });
    let (app, phone, pushkey) = match target {
        PushTarget::Apple { token, sandbox } => {
            // Shown when the notification extension could not do better. The
            // phone looks the text up in the app, in its own language.
            data["default_payload"] = json!({
                "aps": {
                    "alert": { "loc-key": "NOTICE_NEW_MESSAGE" },
                    "mutable-content": 1,
                    "sound": "default",
                },
            });
            let app = if *sandbox { "ios.sandbox" } else { "ios" };
            (app, "iPhone", STANDARD.encode(token))
        }
        PushTarget::WebPush { endpoint } => {
            let keys = PushKeys::find_or_make(secrets, device).await?;
            data["endpoint"] = endpoint.as_str().into();
            data["auth"] = keys.auth().into();
            // Without this the gateway passes on signals that name no message.
            data["events_only"] = true.into();
            // The gateway waits for a number of answers at a time for each of
            // the two, so that another service cannot hold up Google's.
            let app = if way == PushWay::Google {
                "android"
            } else {
                "unifiedpush"
            };
            (app, "Android", keys.public_key())
        }
    };
    Ok(Pusher {
        app_id: format!("{APP_ID}.{app}"),
        pushkey,
        app_display_name: "U社".to_owned(),
        device_display_name: phone.to_owned(),
        profile_tag: Some(device.to_string()),
        lang: "en".to_owned(),
        data: into_map(data),
    })
}

fn into_map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// Sees to it that `wanted` is the one registration of `device` at the
/// server, or that it has none for `None`. Those of other devices and other
/// apps of the account stay as they are.
///
/// The new registration comes before the end of an old one, so no signal is
/// lost between them; for a moment there may be two for one message.
pub async fn keep(pushers: &dyn Pushers, device: &DeviceId, wanted: Option<&Pusher>) -> Result<()> {
    let mut own = pushers.pushers().await?;
    own.retain(|pusher| pusher.profile_tag.as_deref() == Some(device.as_str()));
    if let Some(wanted) = wanted
        && !own.contains(wanted)
    {
        pushers.set_pusher(wanted).await?;
    }
    for old in own {
        if wanted.is_none_or(|new| (&new.app_id, &new.pushkey) != (&old.app_id, &old.pushkey)) {
            pushers.remove_pusher(&old.app_id, &old.pushkey).await?;
        }
    }
    Ok(())
}

/// How far the registration of this phone is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushState {
    /// By which way the signals are to come, as last given to
    /// [`Registration::set_target`]; `None` for by none, and before the app
    /// has said it.
    pub way: Option<PushWay>,
    /// Whether the server of the account knows, as far as this device has
    /// seen. False while nobody is logged in, and while the server is being
    /// told, which goes on until it works.
    pub registered: bool,
}

/// After this long the server is asked again whether the registration is still
/// there: it drops one when the gateway says that the phone is gone, which can
/// be a mistake of the push service.
const LOOK_AGAIN: Duration = Duration::from_secs(24 * 3600);

/// How long to wait after the first failure in a row, twice as long after each
/// further one, and how long at most.
const FIRST_WAIT: Duration = Duration::from_secs(15);
const LONGEST_WAIT: Duration = Duration::from_secs(3600);

/// Keeps this phone registered while the app runs, for whoever is logged in.
///
/// An account counts once it is on this phone for good: while it is being
/// taken over from another phone, that one still gets its messages.
pub struct Registration {
    shared: Arc<Shared>,
    changes: mpsc::UnboundedSender<()>,
}

struct Shared {
    gateway: Gateway,
    /// Where the phone wants its signals. `None` until the app has said it:
    /// nothing changes at the server before that.
    target: Mutex<Option<Option<PushTarget>>>,
    /// Only whoever holds `target` changes it.
    state: watch::Sender<PushState>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Option<Option<PushTarget>>> {
        self.target.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn show_registered(&self, registered: bool) {
        self.state
            .send_if_modified(|state| std::mem::replace(&mut state.registered, registered) != registered);
    }
}

impl Registration {
    /// For `account`, the one that this phone has. The future does the work
    /// until the [`Registration`] is gone.
    pub fn new(
        gateway: Gateway,
        account: Account,
        secrets: Arc<dyn SecretStore>,
        clock: Arc<dyn Clock>,
        network: &dyn Connectivity,
    ) -> (Self, impl Future<Output = ()> + Send + use<>) {
        let shared = Arc::new(Shared {
            gateway,
            target: Mutex::default(),
            state: watch::Sender::new(PushState {
                way: None,
                registered: false,
            }),
        });
        let (changes, changed) = mpsc::unbounded();
        let work = Work {
            shared: Arc::clone(&shared),
            account,
            secrets,
            clock,
            device: None,
            failures: 0,
        };
        let work = work.run(network.subscribe(), changed);
        (Self { shared, changes }, work)
    }

    /// From now on the signals go to `target`, or nowhere for `None`. Returns
    /// before the server knows; [`Self::states`] tells when it does. The app
    /// calls this at every start, so that a registration that has gone
    /// missing comes back.
    ///
    /// Fails as [`Gateway::way`] does, and then nothing changes.
    pub fn set_target(&self, target: Option<PushTarget>) -> Result<()> {
        let way = target.as_ref().map(|target| self.shared.gateway.way(target));
        let way = way.transpose()?;
        let target = Some(target);
        let mut now = self.shared.lock();
        if *now != target {
            *now = target;
            self.shared.state.send_replace(PushState { way, registered: false });
        }
        drop(now);
        // Without a listener the app is closing, and there is nobody to tell.
        let _ = self.changes.unbounded_send(());
        Ok(())
    }

    /// Follows the registration: how it is now, and every later state.
    pub fn states(&self) -> watch::Receiver<PushState> {
        self.shared.state.subscribe()
    }
}

struct Work {
    shared: Arc<Shared>,
    account: Account,
    secrets: Arc<dyn SecretStore>,
    clock: Arc<dyn Clock>,
    /// Which device was logged in when the server was last told: what is
    /// shown is about this one, and so are the failures.
    device: Option<DeviceId>,
    /// In a row.
    failures: u32,
}

impl Work {
    async fn run(mut self, network: BoxStream<'static, NetworkState>, mut changed: mpsc::UnboundedReceiver<()>) {
        let mut network = network.fuse();
        let mut account = pin!(changes(self.account.states()).fuse());
        loop {
            // Several changes before the server is asked are one.
            while changed.try_recv().is_ok() {}
            let state = self.account.state();
            let device = device_of(&state);
            if self.device.as_ref() != device {
                self.device = device.cloned();
                self.failures = 0;
                self.shared.show_registered(false);
            }
            let wait = self.tell(&state).await;
            let due = wait.map(|wait| self.clock.uptime().saturating_add(wait));
            loop {
                let mut wait = pin!(wait_until(&*self.clock, due).fuse());
                select_biased! {
                    change = changed.next() => match change {
                        Some(()) => {
                            self.failures = 0;
                            break;
                        }
                        None => return,
                    },
                    () = account.select_next_some() => {
                        if self.device.as_ref() != device_of(&self.account.state()) {
                            break;
                        }
                    }
                    state = network.select_next_some() => {
                        if self.failures > 0 && state.is_online() {
                            self.failures = 0;
                            break;
                        }
                    }
                    () = wait => break,
                }
            }
        }
    }

    /// Tells the server of the account what it does not know yet, if anything.
    /// Returns how long that holds; `None` for as long as nothing changes.
    async fn tell(&mut self, state: &State) -> Option<Duration> {
        let Some(login) = login_of(state) else {
            if matches!(state.phase, Phase::SignedOut | Phase::ReadOnly) {
                // When this fails, the next start tries again.
                let _ = PushKeys::forget(&*self.secrets).await;
            }
            return None;
        };
        let target = self.shared.lock().clone()?;
        match self.register(login, target.as_ref()).await {
            Ok(()) => {
                self.failures = 0;
                let now = self.shared.lock();
                if now.as_ref() == Some(&target) {
                    self.shared.show_registered(target.is_some());
                }
                Some(LOOK_AGAIN)
            }
            Err(e) => {
                self.failures += 1;
                self.account.refused(&login.device_id, &e).await;
                let asked = Duration::from_millis(e.retry_after_ms.unwrap_or_default());
                Some(wait_after(self.failures).max(asked))
            }
        }
    }

    async fn register(&self, login: &Login, target: Option<&PushTarget>) -> Result<()> {
        let Login { device_id, device, .. } = login;
        let wanted = match target {
            Some(target) => Some(pusher(&self.shared.gateway, device_id, target, &*self.secrets).await?),
            None => None,
        };
        keep(&*device.pushers, device_id, wanted.as_ref()).await
    }
}

/// The login whose account wants its signals on this phone.
fn login_of(state: &State) -> Option<&Login> {
    state.login.as_ref().filter(|_| state.phase == Phase::SignedIn)
}

fn device_of(state: &State) -> Option<&DeviceId> {
    login_of(state).map(|login| &login.device_id)
}

/// Something for every change of the account.
fn changes(states: watch::Receiver<State>) -> impl Stream<Item = ()> {
    stream::unfold(states, |mut states| async {
        states.changed().await.ok()?;
        Some(((), states))
    })
}

/// Waits until the phone has been running for `due`, for ever without one. The
/// time of day is nothing to go by: the user can set it meanwhile.
async fn wait_until(clock: &dyn Clock, due: Option<Duration>) {
    match due {
        Some(due) => clock.sleep(due.saturating_sub(clock.uptime())).await,
        None => pending().await,
    }
}

/// The wait after `failures` failures in a row, at least one.
fn wait_after(failures: u32) -> Duration {
    let doubled = FIRST_WAIT.saturating_mul(1 << (failures - 1).min(16));
    doubled.min(LONGEST_WAIT)
}
